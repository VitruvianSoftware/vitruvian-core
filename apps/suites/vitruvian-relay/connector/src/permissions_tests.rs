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

//! `vrelay permissions` (permissions.rs) and the agent's side of it
//! (privacy.rs `act_on_request`), with a fake agent, a fake clock, a fake
//! opener and a fake asker. Nothing here reaches the real state folder, a
//! running vrelay, `open`, or macOS's dialogs.

use std::cell::{Cell, RefCell};
use std::io::{BufRead, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

use crate::config::Config;
use crate::permissions::*;
use crate::privacy::{self, Asker, Probe, Report, Service, State, ALL};
use crate::state::test_dir;

const NOT_RUNNING: &str =
    "vrelay is not running on this Mac. Run the install again, then try once more.";
const TIMEOUT: &str = "Some questions weren't answered. Run vrelay permissions again any time.";
const LOST: &str = "vrelay took the request but isn't asking (it may have restarted)";
const FDA_Q: &str = "Give remote calls Full Disk Access? This reaches everything, including \
                     Mail, Messages and other apps' data. Most people should say no.";
const FDA_DONE: &str =
    "Click + below the list in System Settings, then drag Vitruvian Desktop Relay \
                        from the Finder window into it. If it's already listed, switch it on.";
const WALK_INTRO: &str =
    "Now switch these on in System Settings, one at a time. Each one waits up to three minutes.";

/// A home and a state folder under a fresh scratch folder, and the rules
/// file with these `allowed_folders`.
fn setup(name: &str, allowed: &[&str]) -> (PathBuf, Config) {
    let root = test_dir(&format!("perm-{name}"));
    let home = root.join("home");
    let state = root.join("state");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&state).unwrap();
    let list: Vec<String> = allowed.iter().map(|a| format!("{a:?}")).collect();
    std::fs::write(
        state.join("rules.toml"),
        format!(
            "hidden = []\nno_prompt = []\nallowed_folders = [{}]\n",
            list.join(", ")
        ),
    )
    .unwrap();
    let (h, s) = (home.display().to_string(), state.display().to_string());
    let cfg = Config::from_lookup(|k| match k {
        "HOME" => Some(h.clone()),
        "VRELAY_HOME" => Some(s.clone()),
        "VRELAY_LOG_DIR" => Some(format!("{s}/logs")),
        _ => None,
    });
    (root, cfg)
}

fn report_with(checked_at: u64, f: impl Fn(Service) -> State) -> Report {
    Report {
        checked_at,
        // (These tests' two clocks agree unless one says otherwise.)
        began: Some(Duration::from_secs(checked_at)),
        responsible: Some(
            "/Users/me/.local/share/vrelay/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay"
                .into(),
        ),
        items: ALL.into_iter().map(|s| (s, f(s))).collect(),
        asking: None,
        handled: None,
        handled_recent: Vec::new(),
        applescript_remembered: false,
    }
}

/// A running (or not) agent whose permission report comes from `report`.
/// Once nudged, it reads the request's id from `dir` (leaving the file) and
/// names it in its reports `answer_after` seconds later, as the real agent
/// does when it has finished asking; never, if `answer_after` is `None`.
struct FakeAgent {
    running: bool,
    report: Box<dyn Fn(u64) -> Option<Report>>,
    nudges: Cell<u32>,
    polls: Cell<u32>,
    dir: Option<PathBuf>,
    answer_after: Option<u64>,
    pending: RefCell<Option<(String, u64)>>,
    /// Names the request only in `handled_recent`, with another id in
    /// `handled` (a later request finished first).
    recent_only: bool,
    /// The agent is running but cannot be signalled (it stopped just now).
    nudge_fails: bool,
}

impl FakeAgent {
    fn new(report: impl Fn(u64) -> Option<Report> + 'static) -> FakeAgent {
        FakeAgent {
            running: true,
            report: Box::new(report),
            nudges: Cell::new(0),
            polls: Cell::new(0),
            dir: None,
            answer_after: None,
            pending: RefCell::new(None),
            recent_only: false,
            nudge_fails: false,
        }
    }

    /// Finishes asking `after` seconds after the nudge.
    fn answering(mut self, dir: &Path, after: u64) -> FakeAgent {
        self.dir = Some(dir.to_path_buf());
        self.answer_after = Some(after);
        self
    }
}

impl AgentStatus for FakeAgent {
    fn running(&self, _now: u64) -> bool {
        self.running
    }
    fn nudge(&self, now: u64) -> bool {
        self.nudges.set(self.nudges.get() + 1);
        if let Some(dir) = &self.dir {
            // (No file once nothing is being asked: the walk's nudges.)
            if let Ok(bytes) = std::fs::read(dir.join(REQUEST_FILE)) {
                let v: Value = serde_json::from_slice(&bytes).unwrap();
                *self.pending.borrow_mut() = Some((v["id"].as_str().unwrap().to_string(), now));
            }
        }
        self.running && !self.nudge_fails
    }
    fn permissions(&self, now: u64) -> Option<Report> {
        self.polls.set(self.polls.get() + 1);
        let mut r = (self.report)(now)?;
        if let (Some((id, at)), Some(after)) = (&*self.pending.borrow(), self.answer_after) {
            if now >= at + after {
                if self.recent_only {
                    r.handled = Some("ffffffffffffffff".into());
                    r.handled_recent = vec![id.clone(), "ffffffffffffffff".into()];
                } else {
                    r.handled = Some(id.clone());
                }
            }
        }
        Some(r)
    }
}

#[derive(Default)]
struct FakeOpener {
    urls: RefCell<Vec<String>>,
    revealed: RefCell<Vec<PathBuf>>,
}

impl Opener for FakeOpener {
    fn open_url(&self, url: &str) {
        self.urls.borrow_mut().push(url.to_string());
    }
    fn reveal(&self, path: &Path) {
        self.revealed.borrow_mut().push(path.to_path_buf());
    }
}

#[derive(Default)]
struct FakeAsker {
    calls: RefCell<Vec<String>>,
}

impl Asker for FakeAsker {
    fn list_folder(&self, path: &Path) {
        self.calls
            .borrow_mut()
            .push(format!("list {}", path.display()));
    }
    fn ask_applescript(&self) {
        self.calls.borrow_mut().push("applescript".into());
    }
    fn ask_accessibility(&self) {
        self.calls.borrow_mut().push("accessibility".into());
    }
    fn ask_screen_recording(&self) {
        self.calls.borrow_mut().push("screen_recording".into());
    }
}

/// A reader that fails the test if anything reads from it.
struct NoInput;

impl Read for NoInput {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        panic!("the input was read");
    }
}

impl BufRead for NoInput {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        panic!("the input was read");
    }
    fn consume(&mut self, _: usize) {}
}

/// A clock that only moves when the code sleeps: `mono` counts the sleeps;
/// `now` (the wall clock) is `mono` plus a skew that can jump (`jumps`: at
/// this much `mono`, move the wall clock by this many seconds), as when the
/// Mac's clock is changed.
struct Clock {
    mono: Cell<u64>,
    skew: Cell<i64>,
    jumps: RefCell<Vec<(u64, i64)>>,
}

impl Clock {
    fn at(t: u64) -> Clock {
        Clock {
            mono: Cell::new(t),
            skew: Cell::new(0),
            jumps: RefCell::new(Vec::new()),
        }
    }
    fn with_jumps(t: u64, jumps: &[(u64, i64)]) -> Clock {
        let c = Clock::at(t);
        *c.jumps.borrow_mut() = jumps.to_vec();
        c
    }
    fn now(&self) -> u64 {
        (self.mono.get() as i64 + self.skew.get()) as u64
    }
    fn mono(&self) -> Duration {
        Duration::from_secs(self.mono.get())
    }
    fn sleep(&self, d: Duration) {
        self.mono.set(self.mono.get() + d.as_secs().max(1));
        let at = self.mono.get();
        self.jumps.borrow_mut().retain(|(when, by)| {
            let due = at >= *when;
            if due {
                self.skew.set(self.skew.get() + by);
            }
            !due
        });
    }
}

thread_local! {
    /// The items of the request as the agent last saw it (at its nudge), for
    /// [`request_items`]: the flow takes an unanswered request back.
    static SEEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Passes everything to the agent, noting the request in the file when it is
/// nudged.
struct Recording<'a> {
    inner: &'a dyn AgentStatus,
    dir: &'a Path,
}

impl AgentStatus for Recording<'_> {
    fn running(&self, now: u64) -> bool {
        self.inner.running(now)
    }
    fn nudge(&self, now: u64) -> bool {
        if let Ok(bytes) = std::fs::read(self.dir.join(REQUEST_FILE)) {
            if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
                let items = v["items"].as_array().cloned().unwrap_or_default();
                SEEN.with(|s| {
                    *s.borrow_mut() = items
                        .iter()
                        .filter_map(|i| i.as_str().map(str::to_string))
                        .collect();
                });
            }
        }
        self.inner.nudge(now)
    }
    fn permissions(&self, now: u64) -> Option<Report> {
        self.inner.permissions(now)
    }
}

/// Runs the flow with this agent, input and opener; returns the result and
/// what it printed.
fn run_flow(
    cfg: &Config,
    interactive: bool,
    input: &mut dyn BufRead,
    agent: &dyn AgentStatus,
    opener: &dyn Opener,
    clock: &Clock,
) -> (crate::Result<()>, String) {
    run_flow_stop(
        cfg,
        interactive,
        input,
        agent,
        opener,
        clock,
        &Stop::never(),
    )
}

/// [`run_flow`] with a [`Stop`] given.
fn run_flow_stop(
    cfg: &Config,
    interactive: bool,
    input: &mut dyn BufRead,
    agent: &dyn AgentStatus,
    opener: &dyn Opener,
    clock: &Clock,
    stop: &Stop,
) -> (crate::Result<()>, String) {
    let mut out = Vec::new();
    let agent = Recording {
        inner: agent,
        dir: &cfg.dir,
    };
    let r = run_with(
        cfg,
        interactive,
        input,
        &mut out,
        opener,
        &agent,
        &|| clock.now(),
        &|| clock.mono(),
        &|d| clock.sleep(d),
        stop,
    );
    (r, String::from_utf8(out).unwrap())
}

/// The items of the request: from the file, or (it was taken back, or taken
/// by the agent) as the agent last saw it.
fn request_items(dir: &Path) -> Vec<String> {
    let Ok(bytes) = std::fs::read(dir.join(REQUEST_FILE)) else {
        return SEEN.with(|s| s.borrow().clone());
    };
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn request_round_trip_and_delete() {
    let (_root, cfg) = setup("round-trip", &["~"]);
    let dir = &cfg.dir;
    let id = write_request(
        dir,
        &[Service::Desktop, Service::AppleScript, Service::Desktop],
        1000,
    )
    .unwrap();
    assert_eq!(id.len(), 16, "{id}");
    assert!(id.chars().all(|c| c.is_ascii_hexdigit()), "{id}");
    let path = dir.join(REQUEST_FILE);
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    // No temporary file is left beside it.
    let names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        names.iter().all(|n| !n.ends_with(".tmp")),
        "left behind: {names:?}"
    );
    assert_eq!(
        take_request(dir, 1100),
        Some(Request {
            id: id.clone(),
            items: vec![Service::Desktop, Service::AppleScript]
        })
    );
    assert!(!path.exists());
    assert_eq!(take_request(dir, 1100), None);
    // Each request has its own id.
    assert_ne!(write_request(dir, &[Service::Desktop], 1000).unwrap(), id);
}

#[test]
fn request_expires() {
    let (_root, cfg) = setup("expires", &["~"]);
    write_request(&cfg.dir, &[Service::Documents], 1000).unwrap();
    assert_eq!(take_request(&cfg.dir, 1301), None);
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
    // At exactly 300 seconds it still counts.
    write_request(&cfg.dir, &[Service::Documents], 1000).unwrap();
    assert_eq!(
        take_request(&cfg.dir, 1300).map(|r| r.items),
        Some(vec![Service::Documents])
    );
}

#[test]
fn request_never_has_paths() {
    let (_root, cfg) = setup("no-paths", &["~"]);
    write_request(&cfg.dir, &ALL, 1000).unwrap();
    let keys: Vec<&str> = ALL.iter().map(|s| s.key()).collect();
    let items = request_items(&cfg.dir);
    assert!(!items.is_empty());
    for i in &items {
        assert!(keys.contains(&i.as_str()), "{i} is not a service key");
        assert!(!i.contains('/'), "{i}");
    }
    // Full Disk Access is never asked for through a request.
    assert!(!items.iter().any(|i| i == "full_disk_access"), "{items:?}");
    let text = std::fs::read_to_string(cfg.dir.join(REQUEST_FILE)).unwrap();
    assert!(!text.contains('/'), "{text}");
}

#[test]
fn act_on_request_maps_fixed_folders() {
    let asker = FakeAsker::default();
    let home = Path::new("/Users/someone");
    privacy::act_on_request(
        &[
            Service::Desktop,
            Service::Documents,
            Service::Downloads,
            Service::AppleScript,
            Service::Accessibility,
            Service::ScreenRecording,
        ],
        home,
        &asker,
    );
    assert_eq!(
        *asker.calls.borrow(),
        vec![
            "list /Users/someone/Desktop",
            "list /Users/someone/Documents",
            "list /Users/someone/Downloads",
            "applescript",
            "accessibility",
            "screen_recording",
        ]
    );
}

#[test]
fn act_on_request_ignores_unknown() {
    let (_root, cfg) = setup("unknown", &["~"]);
    std::fs::write(
        cfg.dir.join(REQUEST_FILE),
        r#"{"id": "ab12", "created_at": 1000, "items": ["desktop", "/etc/passwd", "camera", 7, "full_disk_access"]}"#,
    )
    .unwrap();
    let req = take_request(&cfg.dir, 1000).unwrap();
    assert_eq!(req.items, vec![Service::Desktop]);
    assert_eq!(req.id, "ab12");
    // No id (or an empty or overlong one): dropped.
    for id in [
        "",
        "\"id\": \"\", ",
        &format!("\"id\": \"{}\", ", "a".repeat(65)),
    ] {
        std::fs::write(
            cfg.dir.join(REQUEST_FILE),
            format!(r#"{{{id}"created_at": 1000, "items": ["desktop"]}}"#),
        )
        .unwrap();
        assert_eq!(take_request(&cfg.dir, 1000), None, "{id}");
        assert!(!cfg.dir.join(REQUEST_FILE).exists());
    }
    // Full Disk Access cannot be asked for: nothing happens for it.
    let asker = FakeAsker::default();
    privacy::act_on_request(&[Service::FullDiskAccess], Path::new("/h"), &asker);
    assert!(asker.calls.borrow().is_empty(), "{:?}", asker.calls);
    // A file that is not JSON is dropped too.
    std::fs::write(cfg.dir.join(REQUEST_FILE), "not json").unwrap();
    assert_eq!(take_request(&cfg.dir, 1000), None);
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
}

/// Answers instantly, except for AppleScript, which waits until the test
/// lets it go (as macOS's dialog waits for a click), once per release.
struct BlockingAsker {
    calls: Mutex<Vec<String>>,
    gate: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl BlockingAsker {
    fn new() -> (Arc<BlockingAsker>, std::sync::mpsc::Sender<()>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (
            Arc::new(BlockingAsker {
                calls: Mutex::new(Vec::new()),
                gate: Mutex::new(rx),
            }),
            tx,
        )
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    /// The calls once there are at least `n`: the ask runs on a thread of
    /// its own, so a read can come back before that thread has asked.
    fn calls_after(&self, n: usize) -> Vec<String> {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while self.calls.lock().unwrap().len() < n && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.calls()
    }
}

impl Asker for BlockingAsker {
    fn list_folder(&self, path: &Path) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("list {}", path.display()));
    }
    fn ask_applescript(&self) {
        self.calls.lock().unwrap().push("applescript".into());
        let _ = self.gate.lock().unwrap().recv();
    }
    fn ask_accessibility(&self) {
        self.calls.lock().unwrap().push("accessibility".into());
    }
    fn ask_screen_recording(&self) {
        self.calls.lock().unwrap().push("screen_recording".into());
    }
}

/// Every TCC service not asked yet, AppleScript allowed.
struct PlainProbe;

impl Probe for PlainProbe {
    fn preflight(&self, _: &str) -> Option<i32> {
        Some(2)
    }
    fn applescript(&self) -> State {
        State::Allowed
    }
    fn responsible(&self) -> Option<String> {
        None
    }
}

/// The agent's side, as `vrelay run` calls it: one read at `now`, on a
/// thread of its own, failing the test if it does not return within five
/// seconds (it must never wait for a dialog). `done` is sent to when an
/// asking finishes.
fn read_at(
    asking: &Arc<Asking>,
    cfg: &Config,
    asker: &Arc<BlockingAsker>,
    now: u64,
    done: &std::sync::mpsc::Sender<()>,
) -> Report {
    let (asking, dir, home) = (asking.clone(), cfg.dir.clone(), cfg.home.clone());
    let asker: Arc<dyn Asker + Send + Sync> = asker.clone();
    let done = Mutex::new(done.clone());
    let read_again: crate::link::ReadAgain = Arc::new(move || {
        let _ = done.lock().unwrap().send(());
    });
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let r = ask_and_read(
            &asking,
            &dir,
            &home,
            asker,
            &PlainProbe,
            &|| now,
            &|| Duration::from_secs(now),
            Arc::new(|_| {}),
            &read_again,
        );
        let _ = tx.send(r);
    });
    rx.recv_timeout(Duration::from_secs(5))
        .expect("a read waited for a dialog")
}

#[test]
fn the_agent_asks_on_its_own_thread_and_names_the_request_when_done() {
    let (_root, cfg) = setup("agent", &["~"]);
    let id = write_request(&cfg.dir, &[Service::Downloads], 1000).unwrap();
    let (asker, _release) = BlockingAsker::new();
    let asking = Arc::new(Asking::default());
    let (done_tx, done) = std::sync::mpsc::channel();
    read_at(&asking, &cfg, &asker, 1001, &done_tx);
    done.recv_timeout(Duration::from_secs(5)).expect("done");
    assert_eq!(
        asker.calls(),
        vec![format!("list {}", cfg.home.join("Downloads").display())]
    );
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
    // The next read names it, and nothing is being asked about.
    let r = read_at(&asking, &cfg, &asker, 1002, &done_tx);
    assert_eq!(r.handled.as_deref(), Some(id.as_str()));
    assert_eq!(r.asking, None);
    assert_eq!(r.checked_at, 1002);
    // With no request, it only reads.
    read_at(&asking, &cfg, &asker, 1003, &done_tx);
    assert_eq!(asker.calls().len(), 1);
}

#[test]
fn a_dialog_nobody_answers_holds_up_no_read() {
    let (_root, cfg) = setup("blocked", &["~"]);
    let id = write_request(&cfg.dir, &[Service::AppleScript], 1000).unwrap();
    let (asker, release) = BlockingAsker::new();
    let asking = Arc::new(Asking::default());
    let (done_tx, done) = std::sync::mpsc::channel();
    let waiting = Some(privacy::AskingNow {
        id: Some(id.clone()),
        items: vec![Service::AppleScript],
        since: 1000,
    });
    let r = read_at(&asking, &cfg, &asker, 1000, &done_tx);
    assert_eq!(r.checked_at, 1000);
    assert_eq!(r.asking, waiting);
    // Later ticks still read, and say what waits for an answer.
    for t in [1060, 1120, 1180] {
        let r = read_at(&asking, &cfg, &asker, t, &done_tx);
        assert_eq!(r.checked_at, t);
        assert_eq!(r.asking, waiting);
        assert_eq!(r.handled, None);
        let out = privacy::render(&r);
        assert!(
            out.ends_with("  Waiting for an answer on the Mac: Control other apps (AppleScript)\n"),
            "{out}"
        );
    }
    assert_eq!(asker.calls_after(1), vec!["applescript"]);
    // It is answered: the next read has the answer and the id.
    release.send(()).unwrap();
    done.recv_timeout(Duration::from_secs(5)).expect("done");
    let r = read_at(&asking, &cfg, &asker, 1181, &done_tx);
    assert_eq!(r.asking, None);
    assert_eq!(r.handled.as_deref(), Some(id.as_str()));
}

#[test]
fn a_request_while_asking_waits_its_turn() {
    let (_root, cfg) = setup("deferred", &["~"]);
    write_request(&cfg.dir, &[Service::AppleScript], 1000).unwrap();
    let (asker, release) = BlockingAsker::new();
    let asking = Arc::new(Asking::default());
    let (done_tx, done) = std::sync::mpsc::channel();
    read_at(&asking, &cfg, &asker, 1000, &done_tx);
    // A second request comes while the first still waits.
    let second = write_request(&cfg.dir, &[Service::AppleScript, Service::Desktop], 1010).unwrap();
    let r = read_at(&asking, &cfg, &asker, 1011, &done_tx);
    assert!(
        cfg.dir.join(REQUEST_FILE).exists(),
        "the second request was taken"
    );
    assert_eq!(asker.calls_after(1), vec!["applescript"]);
    assert_eq!(r.asking.unwrap().items, vec![Service::AppleScript]);
    // Once the first is answered, the next read takes the second.
    release.send(()).unwrap();
    done.recv_timeout(Duration::from_secs(5)).expect("done");
    let r = read_at(&asking, &cfg, &asker, 1012, &done_tx);
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
    assert_eq!(
        r.asking.unwrap().items,
        vec![Service::Desktop, Service::AppleScript]
    );
    release.send(()).unwrap();
    done.recv_timeout(Duration::from_secs(5)).expect("done");
    let r = read_at(&asking, &cfg, &asker, 1013, &done_tx);
    assert_eq!(r.handled.as_deref(), Some(second.as_str()));
    assert_eq!(
        asker.calls(),
        vec![
            "applescript".to_string(),
            format!("list {}", cfg.home.join("Desktop").display()),
            "applescript".to_string(),
        ]
    );
}

#[test]
fn no_agent_is_an_error() {
    // The real status reader, over a state folder with no status.json.
    let (_root, cfg) = setup("no-agent", &["~"]);
    let mut out = Vec::new();
    let opener = FakeOpener::default();
    let err = run(&cfg, true, &mut NoInput, &mut out, &opener, &Stop::never()).unwrap_err();
    assert_eq!(err, NOT_RUNNING);
    // And with the injected one.
    let mut agent = FakeAgent::new(|_| None);
    agent.running = false;
    let clock = Clock::at(1000);
    let (r, _) = run_flow(&cfg, true, &mut NoInput, &agent, &opener, &clock);
    assert_eq!(r.unwrap_err(), NOT_RUNNING);
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
}

#[test]
fn non_interactive_never_asks() {
    let (_root, cfg) = setup("non-interactive", &["~"]);
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::NotAsked)));
    let opener = FakeOpener::default();
    let clock = Clock::at(1000);
    let (r, out) = run_flow(&cfg, false, &mut NoInput, &agent, &opener, &clock);
    r.unwrap();
    assert!(
        out.starts_with("Permissions (checked as Vitruvian Desktop Relay):\n"),
        "{out}"
    );
    assert!(
        out.ends_with("Run this in a terminal on the Mac to set them up.\n"),
        "{out}"
    );
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
    assert_eq!(agent.nudges.get(), 0);
    assert!(opener.urls.borrow().is_empty());
}

#[test]
fn recommended_only_inside_allowed_folders() {
    let (_root, cfg) = setup("recommended", &["~/Documents"]);
    // Everything not asked yet; the answers come back at once.
    let agent = FakeAgent::new(|now| {
        Some(report_with(now, |s| {
            if now > 1000 && s == Service::Documents {
                State::Allowed
            } else {
                State::NotAsked
            }
        }))
    })
    .answering(&cfg.dir, 1);
    let opener = FakeOpener::default();
    let clock = Clock::at(1000);
    // Yes to the folders, no to each of the four optional ones.
    let mut input = Cursor::new("\nn\nn\nn\nn\n");
    let (r, out) = run_flow(&cfg, true, &mut input, &agent, &opener, &clock);
    r.unwrap();
    assert!(
        out.contains(
            "macOS will now ask about: Documents folder. Click Allow for each one you want \
             remote calls to reach. Continue? [Y/n] "
        ),
        "{out}"
    );
    assert!(!out.contains("ask about: Desktop"), "{out}");
    assert_eq!(request_items(&cfg.dir), vec!["documents"]);
    assert_eq!(agent.nudges.get(), 1);
    // A folder inside the allowed one is reachable too, so its parent is
    // offered; one outside is not.
    let (_root2, cfg2) = setup(
        "recommended-nested",
        &["~/Downloads/work", "/nonexistent-elsewhere"],
    );
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::NotAsked)));
    let mut input = Cursor::new("n\nn\nn\nn\nn\n");
    let (r, out) = run_flow(&cfg2, true, &mut input, &agent, &opener, &clock);
    r.unwrap();
    assert!(
        out.contains("macOS will now ask about: Downloads folder. "),
        "{out}"
    );
    // No to everything: nothing is asked for.
    assert!(!cfg2.dir.join(REQUEST_FILE).exists());
    assert_eq!(agent.nudges.get(), 0);
}

#[test]
fn optional_questions_say_exactly_this_and_default_to_no() {
    let (_root, cfg) = setup("optional", &[]);
    let agent = FakeAgent::new(|now| {
        Some(report_with(now, |s| {
            if now > 1000 || s == Service::Accessibility {
                State::Allowed
            } else {
                State::NotAsked
            }
        }))
    })
    .answering(&cfg.dir, 1);
    let opener = FakeOpener::default();
    let clock = Clock::at(1000);
    // AppleScript: yes; Screen Recording: blank (no); Full Disk Access: blank (no).
    let mut input = Cursor::new("y\n\n\n");
    let (r, out) = run_flow(&cfg, true, &mut input, &agent, &opener, &clock);
    r.unwrap();
    // No folders are allowed, so none is offered.
    assert!(!out.contains("macOS will now ask about"), "{out}");
    assert!(
        out.contains("Let remote calls control other apps with AppleScript? [y/N] "),
        "{out}"
    );
    // Already allowed: not asked again.
    assert!(!out.contains("press keys and click"), "{out}");
    assert!(
        out.contains("Let remote calls see your screen? [y/N] "),
        "{out}"
    );
    assert!(out.contains(&format!("{FDA_Q} [y/N] ")), "{out}");
    assert_eq!(request_items(&cfg.dir), vec!["applescript"]);
    assert!(opener.urls.borrow().is_empty());
    // The accessibility question, word for word.
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::NotAsked)));
    let mut input = Cursor::new("n\nn\nn\nn\n");
    let (_, out) = run_flow(&cfg, true, &mut input, &agent, &opener, &clock);
    assert!(
        out.contains(
            "Let remote calls press keys and click for you? This also lets them read what \
             apps show. [y/N] "
        ),
        "{out}"
    );
}

#[test]
fn full_disk_access_alone_opens_only_its_pane_and_reveals() {
    let (_root, cfg) = setup("fda", &[]);
    // It never turns on: the walk gives up on it after its time.
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::NotAsked)));
    let opener = FakeOpener::default();
    let clock = Clock::at(1000);
    // No to AppleScript, Accessibility and Screen Recording; yes to Full Disk Access.
    let mut input = Cursor::new("n\nn\nn\ny\n");
    let (r, out) = run_flow(&cfg, true, &mut input, &agent, &opener, &clock);
    r.unwrap();
    assert_eq!(
        *opener.urls.borrow(),
        vec![Service::FullDiskAccess.settings_url()]
    );
    assert_eq!(
        *opener.revealed.borrow(),
        vec![cfg
            .home
            .join(".local/share/vrelay/Vitruvian Desktop Relay.app")]
    );
    assert!(out.contains(FDA_DONE), "{out}");
    assert!(out.ends_with(&not_on_yet("Full Disk Access")), "{out}");
    // Nothing else was chosen: no request, and no wait for dialogs.
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
    // With something else chosen too, the request still never names it.
    let opener = FakeOpener::default();
    let mut input = Cursor::new("y\nn\nn\ny\n");
    let (r, _) = run_flow(&cfg, true, &mut input, &agent, &opener, &clock);
    r.unwrap();
    let items = request_items(&cfg.dir);
    assert_eq!(items, vec!["applescript"]);
    assert_eq!(opener.urls.borrow().len(), 1);
}

#[test]
fn waits_then_reports_timeout() {
    let (_root, cfg) = setup("timeout", &["~"]);
    // Nobody answers: everything stays not asked.
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::NotAsked)));
    let opener = FakeOpener::default();
    let clock = Clock::at(1000);
    let mut input = Cursor::new("\nn\nn\nn\nn\n");
    let (r, out) = run_flow(&cfg, true, &mut input, &agent, &opener, &clock);
    r.unwrap();
    assert!(out.ends_with(&format!("{TIMEOUT}\n")), "{out}");
    let waited = clock.now() - 1000;
    assert!((120..=121).contains(&waited), "waited {waited} s");
    assert_eq!(
        request_items(&cfg.dir),
        vec!["desktop", "documents", "downloads"]
    );
    assert_eq!(agent.nudges.get(), 1);
}

#[test]
fn stops_waiting_when_answered() {
    let (_root, cfg) = setup("answered", &["~"]);
    let start = 1000;
    let agent = FakeAgent::new(move |now| {
        Some(report_with(now, |s| {
            if now >= start + 3 && s != Service::FullDiskAccess {
                State::Allowed
            } else {
                State::NotAsked
            }
        }))
    })
    .answering(&cfg.dir, 3);
    let opener = FakeOpener::default();
    let clock = Clock::at(start);
    let mut input = Cursor::new("\nn\nn\nn\nn\n");
    let (r, out) = run_flow(&cfg, true, &mut input, &agent, &opener, &clock);
    r.unwrap();
    // One read before the questions, then at most three while waiting.
    let polls = agent.polls.get() - 1;
    assert!(polls <= 3, "polled {polls} times");
    assert!(!out.contains(TIMEOUT), "{out}");
    assert!(out.ends_with("  Screen Recording: allowed\n"), "{out}");
}

#[test]
fn a_report_from_the_same_second_is_not_an_answer() {
    let (_root, cfg) = setup("same-second", &["~"]);
    // Every report is as fresh as can be and already says something other
    // than "not asked" for AppleScript, but the agent only finishes asking
    // three seconds after the nudge: until a report names the request, the
    // answers are not in.
    let agent = FakeAgent::new(|now| {
        Some(report_with(now, |s| {
            if s == Service::AppleScript {
                State::NotAllowed
            } else {
                State::Allowed
            }
        }))
    })
    .answering(&cfg.dir, 3);
    let opener = FakeOpener::default();
    let clock = Clock::at(1010);
    let mut input = Cursor::new("y\n");
    let (r, out) = run_flow(&cfg, true, &mut input, &agent, &opener, &clock);
    r.unwrap();
    assert_eq!(
        clock.now() - 1010,
        3,
        "stopped before the request was handled"
    );
    assert!(!out.contains(TIMEOUT), "{out}");
    // A report that never names it is never an answer. (The agent took the
    // first request off the disk.)
    std::fs::remove_file(cfg.dir.join(REQUEST_FILE)).unwrap();
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::Unknown)));
    let mut input = Cursor::new("y\nn\nn\nn\n");
    let (r, out) = run_flow(&cfg, true, &mut input, &agent, &opener, &clock);
    r.unwrap();
    assert!(out.ends_with(&format!("{TIMEOUT}\n")), "{out}");
}

const NO_SYSTEM_EVENTS: &str =
    "Couldn't ask about AppleScript: System Events didn't start. Try again in a minute.";
const NO_QUESTION: &str = "macOS didn't show the AppleScript question.";
const ACCESSIBILITY_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
const SCREEN_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
const FDA_URL: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";

fn turn_on(pane: &str) -> String {
    format!(
        "Switch on Vitruvian Desktop Relay under {pane}. If it isn't listed, click + and drag it \
         in from the Finder window."
    )
}

fn not_on_yet(label: &str) -> String {
    format!("{label} isn't on yet. Run vrelay permissions again any time.\n")
}

/// An opener that notes the time (the test's clock) of each pane it opens
/// and each time it shows the app.
struct StampedOpener<'a> {
    clock: &'a Clock,
    urls: RefCell<Vec<(u64, String)>>,
    revealed: RefCell<Vec<(u64, PathBuf)>>,
}

impl<'a> StampedOpener<'a> {
    fn new(clock: &'a Clock) -> StampedOpener<'a> {
        StampedOpener {
            clock,
            urls: RefCell::new(Vec::new()),
            revealed: RefCell::new(Vec::new()),
        }
    }
    /// The panes, in the order opened.
    fn panes(&self) -> Vec<String> {
        self.urls.borrow().iter().map(|(_, u)| u.clone()).collect()
    }
}

impl Opener for StampedOpener<'_> {
    fn open_url(&self, url: &str) {
        self.urls
            .borrow_mut()
            .push((self.clock.mono.get(), url.to_string()));
    }
    fn reveal(&self, path: &Path) {
        self.revealed
            .borrow_mut()
            .push((self.clock.mono.get(), path.to_path_buf()));
    }
}

/// What a whole run did: what it printed, the panes it opened and when (on
/// the test's monotonic clock), when it showed the app, and when it ended.
struct Walked {
    cfg: Config,
    out: String,
    panes: Vec<String>,
    opened: Vec<u64>,
    revealed: Vec<u64>,
    ended: u64,
}

/// The whole flow with an agent whose reports are `reports(now)` (`None`:
/// none), finishing asking `answering` seconds after the nudge (the request
/// is written at 1000, so one second means the dialogs are done at 1001);
/// never, if `None`. `answers` go to the questions (AppleScript,
/// Accessibility, Screen Recording, Full Disk Access; no folders are offered).
fn walk_with(
    name: &str,
    answers: &str,
    answering: Option<u64>,
    clock: Clock,
    reports: impl Fn(u64) -> Option<Report> + 'static,
) -> Walked {
    let (_root, cfg) = setup(name, &[]);
    let mut agent = FakeAgent::new(reports);
    if let Some(after) = answering {
        agent = agent.answering(&cfg.dir, after);
    }
    let opener = StampedOpener::new(&clock);
    let mut input = Cursor::new(answers.to_string());
    let (r, out) = run_flow(&cfg, true, &mut input, &agent, &opener, &clock);
    r.unwrap();
    let opened: Vec<u64> = opener.urls.borrow().iter().map(|(t, _)| *t).collect();
    let revealed: Vec<u64> = opener.revealed.borrow().iter().map(|(t, _)| *t).collect();
    let panes = opener.panes();
    Walked {
        panes,
        opened,
        revealed,
        ended: clock.mono.get(),
        out,
        cfg,
    }
}

/// [`walk_with`], the dialogs done at 1001, reports (fresh: read at `now`)
/// saying `state(now, service)`, or nothing when `gone(now)`.
fn walk_flow(
    name: &str,
    answers: &str,
    gone: impl Fn(u64) -> bool + 'static,
    state: impl Fn(u64, Service) -> State + 'static,
) -> Walked {
    walk_with(name, answers, Some(1), Clock::at(1000), move |now| {
        (!gone(now)).then(|| report_with(now, |s| state(now, s)))
    })
}

#[test]
fn the_walk_takes_one_pane_at_a_time_each_after_the_one_before_is_allowed() {
    // All four chosen. Accessibility turns on at 1030, Screen Recording at
    // 1050, Full Disk Access at 1070.
    let on = |s: Service| match s {
        Service::Accessibility => 1030,
        Service::ScreenRecording => 1050,
        Service::FullDiskAccess => 1070,
        // (Still to be asked at the start, so its question comes first.)
        _ => u64::MAX,
    };
    let w = walk_flow(
        "walk-order",
        "n\ny\ny\ny\n",
        |_| false,
        move |now, s| {
            if now >= on(s) {
                State::Allowed
            } else {
                State::NotAllowed
            }
        },
    );
    assert_eq!(
        w.panes,
        vec![ACCESSIBILITY_URL, SCREEN_URL, FDA_URL],
        "{}",
        w.out
    );
    // The first after the dialogs (1001), then each only once the one before
    // reads allowed, and within a poll (2 s) of it.
    assert!((1001..1005).contains(&w.opened[0]), "{:?}", w.opened);
    assert!((1030..1034).contains(&w.opened[1]), "{:?}", w.opened);
    assert!((1050..1054).contains(&w.opened[2]), "{:?}", w.opened);
    // The app is shown once, with the first pane.
    assert_eq!(w.revealed, vec![w.opened[0]]);
    // Said in order, one line each.
    let order = [
        turn_on("Accessibility"),
        "Accessibility (keys and clicks): allowed".to_string(),
        turn_on("Screen & System Audio Recording"),
        "Screen Recording: allowed".to_string(),
        FDA_DONE.to_string(),
        "Full Disk Access: allowed".to_string(),
    ];
    let mut from = 0;
    for line in &order {
        let at = w.out[from..]
            .find(line.as_str())
            .unwrap_or_else(|| panic!("{line:?} not in order in {}", w.out));
        from += at + line.len();
    }
    assert!(!w.out.contains("isn't on yet"), "{}", w.out);
}

#[test]
fn an_item_gets_180_seconds_then_the_walk_moves_on_with_a_line() {
    // Accessibility never turns on; Screen Recording is on as soon as it is
    // asked for.
    let w = walk_flow(
        "walk-timeout",
        "n\ny\ny\nn\n",
        |_| false,
        |now, s| match s {
            Service::ScreenRecording if now > 1000 => State::Allowed,
            _ => State::NotAllowed,
        },
    );
    // (Screen Recording reads allowed once the dialogs are done, so it is
    // skipped: only Accessibility is walked, and it times out.)
    assert_eq!(w.panes, vec![ACCESSIBILITY_URL], "{}", w.out);
    assert!(
        w.out
            .ends_with(&not_on_yet("Accessibility (keys and clicks)")),
        "{}",
        w.out
    );
    assert!(
        (180..=183).contains(&(w.ended - w.opened[0])),
        "walked {} s",
        w.ended - w.opened[0]
    );
    // And when one times out and the next is waiting, it opens after it.
    let w = walk_flow(
        "walk-timeout-next",
        "n\ny\ny\nn\n",
        |_| false,
        |now, s| match s {
            Service::Accessibility => State::NotAllowed,
            Service::ScreenRecording if now >= 1200 => State::Allowed,
            _ => State::NotAllowed,
        },
    );
    assert_eq!(w.panes, vec![ACCESSIBILITY_URL, SCREEN_URL], "{}", w.out);
    assert!(
        (180..=183).contains(&(w.opened[1] - w.opened[0])),
        "{:?}",
        w.opened
    );
    assert_eq!(w.revealed.len(), 1);
    let timed_out = w
        .out
        .find(&not_on_yet("Accessibility (keys and clicks)"))
        .unwrap();
    let screen_line = w
        .out
        .find(&turn_on("Screen & System Audio Recording"))
        .unwrap();
    assert!(timed_out < screen_line, "{}", w.out);
    assert!(w.out.ends_with("Screen Recording: allowed\n"), "{}", w.out);
}

#[test]
fn an_item_that_is_already_allowed_is_skipped() {
    let w = walk_flow(
        "walk-skip",
        "n\ny\ny\ny\n",
        |_| false,
        |now, s| match s {
            Service::Accessibility | Service::FullDiskAccess if now > 1000 => State::Allowed,
            Service::ScreenRecording if now >= 1010 => State::Allowed,
            _ => State::NotAllowed,
        },
    );
    assert_eq!(w.panes, vec![SCREEN_URL], "{}", w.out);
    assert_eq!(w.revealed.len(), 1);
    assert!(!w.out.contains(&turn_on("Accessibility")), "{}", w.out);
}

#[test]
fn nothing_opens_while_the_questions_are_asked_or_the_dialogs_wait() {
    // AppleScript's dialog and Full Disk Access chosen: Settings only opens
    // once the dialogs are done (1001), and then only Full Disk Access.
    let w = walk_flow(
        "walk-after-dialogs",
        "y\nn\nn\ny\n",
        |_| false,
        |now, s| match s {
            Service::AppleScript if now > 1000 => State::Allowed,
            Service::FullDiskAccess if now >= 1020 => State::Allowed,
            _ => State::NotAllowed,
        },
    );
    assert_eq!(request_items(&w.cfg.dir), vec!["applescript"]);
    assert_eq!(w.panes, vec![FDA_URL], "{}", w.out);
    assert!(
        w.opened[0] > 1000,
        "opened during the questions: {:?}",
        w.opened
    );
    assert_eq!(w.revealed.len(), 1);
    assert!(
        w.out.contains("Answer the questions macOS shows")
            && w.out.find("Answer the questions").unwrap() < w.out.find(FDA_DONE).unwrap(),
        "{}",
        w.out
    );
}

#[test]
fn an_agent_that_restarts_in_the_middle_does_not_end_the_walk() {
    // No report at all from 1005 to 1040 (the agent quits and reopens after
    // Screen Recording is switched on), then Accessibility reads allowed.
    let w = walk_flow(
        "walk-restart",
        "n\ny\nn\nn\n",
        |now| (1005..1040).contains(&now),
        |now, s| match s {
            Service::Accessibility if now >= 1040 => State::Allowed,
            _ => State::NotAllowed,
        },
    );
    assert_eq!(w.panes, vec![ACCESSIBILITY_URL]);
    assert!(
        w.out
            .ends_with("Accessibility (keys and clicks): allowed\n"),
        "{}",
        w.out
    );
    assert!(!w.out.contains("isn't on yet"), "{}", w.out);
    assert!((1040..1044).contains(&w.ended), "{}", w.ended);
}

/// A report as the agent writes it, read at `checked_at`.
fn read_at_time(checked_at: u64, f: impl Fn(Service) -> State) -> Report {
    report_with(checked_at, f)
}

#[test]
fn an_old_report_is_never_taken_for_the_answer() {
    // From 1010 every report says Accessibility is allowed, but it was read
    // at 1005, before the walk's nudges (the first is at 1001, each later
    // one at or after 1003): it proves nothing, so the walk times out.
    let w = walk_with(
        "walk-old-report",
        "n\ny\nn\nn\n",
        Some(1),
        Clock::at(1000),
        |now| {
            Some(if now >= 1010 {
                read_at_time(1005, |s| {
                    if s == Service::Accessibility {
                        State::Allowed
                    } else {
                        State::NotAllowed
                    }
                })
            } else {
                read_at_time(now, |_| State::NotAllowed)
            })
        },
    );
    assert_eq!(w.panes, vec![ACCESSIBILITY_URL], "{}", w.out);
    assert!(
        w.out
            .ends_with(&not_on_yet("Accessibility (keys and clicks)")),
        "{}",
        w.out
    );
    assert!(!w.out.contains("keys and clicks): allowed"), "{}", w.out);
    // The same switch, read after a nudge, is believed (at the next poll).
    let w = walk_with(
        "walk-fresh-report",
        "n\ny\nn\nn\n",
        Some(1),
        Clock::at(1000),
        |now| {
            Some(read_at_time(now, |s| {
                if s == Service::Accessibility && now >= 1030 {
                    State::Allowed
                } else {
                    State::NotAllowed
                }
            }))
        },
    );
    assert!(
        w.out
            .ends_with("Accessibility (keys and clicks): allowed\n"),
        "{}",
        w.out
    );
    assert!((1030..1034).contains(&w.ended), "{}", w.ended);
}

#[test]
fn one_last_read_after_the_deadline_comes_before_giving_up() {
    // The walk starts at 1001, so its 180 s end at 1181. Switched on in the
    // very last second, it is seen by the read after the deadline.
    for (on, seen) in [(1181, true), (1182, false)] {
        let w = walk_flow(
            "walk-last-read",
            "n\ny\nn\nn\n",
            |_| false,
            move |now, s| {
                if s == Service::Accessibility && now >= on {
                    State::Allowed
                } else {
                    State::NotAllowed
                }
            },
        );
        assert_eq!(w.opened, vec![1001], "{}", w.out);
        assert_eq!(
            w.out
                .ends_with("Accessibility (keys and clicks): allowed\n"),
            seen,
            "on at {on}: {}",
            w.out
        );
        assert_eq!(
            w.out.contains("isn't on yet"),
            !seen,
            "on at {on}: {}",
            w.out
        );
        assert_eq!(w.ended, 1181);
    }
}

#[test]
fn no_report_for_the_whole_time_still_times_out() {
    // The agent is gone from 1002 on and never comes back.
    let w = walk_flow(
        "walk-gone",
        "n\ny\ny\nn\n",
        |now| now >= 1002,
        |_, _| State::NotAllowed,
    );
    assert_eq!(w.panes, vec![ACCESSIBILITY_URL, SCREEN_URL], "{}", w.out);
    // Each item gets its 180 s, then the next: 1001, 1181, and the end.
    assert_eq!(w.opened, vec![1001, 1181], "{}", w.out);
    assert_eq!(w.ended, 1361);
    assert_eq!(w.out.matches("isn't on yet").count(), 2, "{}", w.out);
}

#[test]
fn a_clock_that_jumps_neither_shortens_nor_stretches_the_wait() {
    // The wall clock goes an hour forward, then two hours back, during the
    // walk; the 180 s are on the monotonic clock.
    let clock = Clock::with_jumps(1000, &[(1030, 3600), (1060, -7200)]);
    let w = walk_with("walk-jumps", "n\ny\nn\nn\n", Some(1), clock, |now| {
        Some(read_at_time(now, |_| State::NotAllowed))
    });
    assert_eq!(w.panes, vec![ACCESSIBILITY_URL], "{}", w.out);
    assert!(
        w.out
            .ends_with(&not_on_yet("Accessibility (keys and clicks)")),
        "{}",
        w.out
    );
    assert_eq!(w.ended - w.opened[0], 180, "{:?}", (w.opened, w.ended));
}

#[test]
fn a_wait_for_dialogs_that_times_out_is_followed_by_the_walk() {
    // Nobody answers the dialogs: 120 s, the line about it, and then the
    // walk goes on to the pane (switched on at 1200).
    let w = walk_with(
        "walk-after-timeout",
        "n\ny\nn\nn\n",
        None,
        Clock::at(1000),
        |now| {
            Some(read_at_time(now, |s| {
                if s == Service::Accessibility && now >= 1200 {
                    State::Allowed
                } else {
                    State::NotAllowed
                }
            }))
        },
    );
    assert_eq!(w.panes, vec![ACCESSIBILITY_URL], "{}", w.out);
    assert_eq!(w.opened, vec![1120], "{}", w.out);
    let timed_out = w.out.find(TIMEOUT).expect("the dialogs' timeout line");
    let intro = w.out.find(WALK_INTRO).expect("the walk's first line");
    assert!(timed_out < intro, "{}", w.out);
    assert!(
        w.out
            .ends_with("Accessibility (keys and clicks): allowed\n"),
        "{}",
        w.out
    );
}

#[test]
fn the_walk_says_up_front_that_each_item_waits_three_minutes() {
    let w = walk_flow(
        "walk-intro",
        "n\ny\ny\ny\n",
        |_| false,
        |_, _| State::NotAllowed,
    );
    // Once, before the first pane's line, not before each.
    assert_eq!(w.out.matches(WALK_INTRO).count(), 1, "{}", w.out);
    assert!(
        w.out.find(WALK_INTRO).unwrap() < w.out.find(&turn_on("Accessibility")).unwrap(),
        "{}",
        w.out
    );
    assert!(w.out.contains(FDA_DONE), "{}", w.out);
}

#[test]
fn the_walk_asks_the_agent_to_read_again_every_two_seconds() {
    let (_root, cfg) = setup("walk-nudges", &[]);
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::NotAsked)));
    let clock = Clock::at(1000);
    let mut input = Cursor::new("n\nn\nn\ny\n");
    let (r, _) = run_flow(
        &cfg,
        true,
        &mut input,
        &agent,
        &FakeOpener::default(),
        &clock,
    );
    r.unwrap();
    // 180 s of 2 s polls, one nudge each (clock jumps in whole seconds).
    assert_eq!(agent.nudges.get(), 90);
    assert_eq!(clock.now(), 1180);
}

#[test]
fn every_service_has_a_pane_name_and_the_pane_lines_use_them() {
    // (`pane_name` has no catch-all, so a new service must be named here.)
    for s in ALL {
        assert!(!pane_name(s).is_empty(), "{s:?}");
    }
    assert_eq!(pane_name(Service::Accessibility), "Accessibility");
    assert_eq!(
        pane_name(Service::ScreenRecording),
        "Screen & System Audio Recording"
    );
}

/// What `f` says from 1001 on, once the dialogs are done; unknown before.
fn after(f: impl Fn(Service) -> State + 'static) -> impl Fn(u64, Service) -> State {
    move |now, s| if now > 1000 { f(s) } else { State::Unknown }
}

#[test]
fn nothing_opens_when_nothing_needs_settings() {
    // All chosen, all allowed by the time the dialogs are done.
    let w = walk_flow(
        "on-already",
        "n\ny\ny\nn\n",
        |_| false,
        after(|_| State::Allowed),
    );
    assert!(w.panes.is_empty(), "{:?}", w.panes);
    assert!(w.revealed.is_empty());
    assert!(!w.out.contains(WALK_INTRO), "{}", w.out);
    // Only AppleScript chosen (answered, whatever the others read).
    let w = walk_flow(
        "applescript-only",
        "y\nn\nn\nn\n",
        |_| false,
        after(|s| match s {
            Service::AppleScript => State::Allowed,
            _ => State::NotAllowed,
        }),
    );
    assert!(w.panes.is_empty(), "{:?}", w.panes);
    assert!(w.revealed.is_empty());
    assert!(!w.out.contains("Switch on"), "{}", w.out);
}

#[test]
fn applescript_not_asked_after_asking_says_macos_showed_nothing() {
    let w = walk_flow(
        "no-question",
        "y\nn\nn\nn\n",
        |_| false,
        after(|s| match s {
            Service::AppleScript => State::NotAsked,
            _ => State::Allowed,
        }),
    );
    assert!(w.out.ends_with(&format!("{NO_QUESTION}\n")), "{}", w.out);
    assert!(w.panes.is_empty());
    // Answered either way: no such line.
    for answer in [State::Allowed, State::NotAllowed] {
        let w = walk_flow(
            "question-answered",
            "y\nn\nn\nn\n",
            |_| false,
            after(move |s| match s {
                Service::AppleScript => answer,
                _ => State::Allowed,
            }),
        );
        assert!(!w.out.contains(NO_QUESTION), "{answer:?}: {}", w.out);
    }
    // Before the asking is done it proves nothing.
    let (_root, cfg) = setup("no-question-unanswered", &[]);
    let agent = FakeAgent::new(|now| {
        Some(report_with(now, |s| match s {
            Service::AppleScript => State::NotAsked,
            _ => State::Allowed,
        }))
    });
    let mut input = Cursor::new("y\nn\nn\nn\n");
    let (_, out) = run_flow(
        &cfg,
        true,
        &mut input,
        &agent,
        &FakeOpener::default(),
        &Clock::at(1000),
    );
    assert!(!out.contains(NO_QUESTION), "{out}");
    assert!(out.ends_with(&format!("{TIMEOUT}\n")), "{out}");
}

#[test]
fn applescript_still_unknown_after_asking_is_not_an_answer() {
    let (_root, cfg) = setup("no-system-events", &[]);
    // System Events never started: the asking finished, AppleScript still
    // reads unknown.
    let agent = FakeAgent::new(|now| {
        Some(report_with(now, |s| {
            if s == Service::AppleScript {
                State::Unknown
            } else {
                State::Allowed
            }
        }))
    })
    .answering(&cfg.dir, 1);
    let clock = Clock::at(1000);
    let mut input = Cursor::new("y\n");
    let (r, out) = run_flow(
        &cfg,
        true,
        &mut input,
        &agent,
        &FakeOpener::default(),
        &clock,
    );
    r.unwrap();
    assert!(out.ends_with(&format!("{NO_SYSTEM_EVENTS}\n")), "{out}");
    // Answered: no such line. (The agent took the request off the disk.)
    for answer in [State::Allowed, State::NotAllowed] {
        let _ = std::fs::remove_file(cfg.dir.join(REQUEST_FILE));
        let agent = FakeAgent::new(move |now| {
            Some(report_with(now, |s| match s {
                Service::AppleScript if now > 1000 => answer,
                Service::AppleScript => State::Unknown,
                _ => State::Allowed,
            }))
        })
        .answering(&cfg.dir, 1);
        let clock = Clock::at(1000);
        let mut input = Cursor::new("y\n");
        let (r, out) = run_flow(
            &cfg,
            true,
            &mut input,
            &agent,
            &FakeOpener::default(),
            &clock,
        );
        r.unwrap();
        assert!(!out.contains(NO_SYSTEM_EVENTS), "{answer:?}: {out}");
        // (The agent takes the request off the disk.)
        let _ = std::fs::remove_file(cfg.dir.join(REQUEST_FILE));
    }
}

/// A stand-in for the child process that reads macOS: answers from a queue,
/// counting its runs.
struct ScriptedChild {
    answers: Mutex<std::collections::VecDeque<String>>,
    runs: std::sync::atomic::AtomicUsize,
}

impl privacy::ProbeChild for ScriptedChild {
    fn run(&self) -> std::result::Result<String, String> {
        self.runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| "no more answers".to_string())
    }
}

fn reading_line(code: i32) -> String {
    struct All(i32);
    impl Probe for All {
        fn preflight(&self, _: &str) -> Option<i32> {
            Some(self.0)
        }
        fn applescript(&self) -> State {
            privacy::state_from_preflight(Some(self.0))
        }
        fn responsible(&self) -> Option<String> {
            None
        }
    }
    privacy::ProbeReading::read(&All(code)).to_line()
}

/// The guard on the root of the stale-reads bug: the agent's check reads
/// through its child every time, so a change the person makes (a dialog
/// answered, a switch turned on) shows at the next read, and no read happens
/// in the agent's own process.
#[test]
fn the_agents_check_asks_a_child_for_every_read() {
    let (_root, cfg) = setup("agent-check", &["~"]);
    let child = Arc::new(ScriptedChild {
        answers: Mutex::new([reading_line(2), reading_line(0), "garbage".to_string()].into()),
        runs: Default::default(),
    });
    let (asker, _release) = BlockingAsker::new();
    let clock = Arc::new(Mutex::new(1000u64));
    let c = clock.clone();
    let logged: Arc<Mutex<Vec<String>>> = Default::default();
    let l = logged.clone();
    let check = agent_check(
        cfg.dir.clone(),
        cfg.home.clone(),
        asker,
        child.clone(),
        Arc::new(move || *c.lock().unwrap()),
        Arc::new(move |m: &str| l.lock().unwrap().push(m.to_string())),
    );
    let again: crate::link::ReadAgain = Arc::new(|| {});
    let states = |r: &Report| r.items.iter().map(|(_, st)| *st).collect::<Vec<_>>();
    let runs = || child.runs.load(std::sync::atomic::Ordering::SeqCst);

    let before = crate::state::uptime();
    let first = check(&again);
    // On the clock the commands compare it with (see `LostWatch`).
    let began = first.began.expect("a start time");
    assert!(Duration::ZERO < before && before <= began);
    assert!(began <= crate::state::uptime());
    assert_eq!(runs(), 1);
    assert!(states(&first).iter().all(|s| *s == State::NotAsked));
    // The person answered Allow: the next read says so, though nothing in
    // this process changed.
    *clock.lock().unwrap() = 1060;
    let second = check(&again);
    assert_eq!(runs(), 2);
    assert!(states(&second).iter().all(|s| *s == State::Allowed));
    assert_eq!(second.checked_at, 1060);
    // A child that fails gives unknown, not the reading before it.
    let third = check(&again);
    assert_eq!(runs(), 3);
    assert!(states(&third).iter().all(|s| *s == State::Unknown));
    assert_eq!(
        logged.lock().unwrap().len(),
        1,
        "{:?}",
        logged.lock().unwrap()
    );
}

/// The agent's check keeps AppleScript's last definite answer across reads
/// (each read is a new child): "allowed", then System Events not running
/// (-600) still says allowed, and a renamed app forgets it.
#[test]
fn the_agents_check_keeps_the_applescript_answer_while_system_events_is_off() {
    let (_root, cfg) = setup("agent-check-applescript", &["~"]);
    let line = |state: State, code: Option<i32>, who: &str| {
        let mut r = privacy::ProbeReading::none();
        r.applescript = state;
        r.applescript_code = code;
        r.responsible = Some(who.to_string());
        r.to_line()
    };
    let app = "/Apps/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay";
    let child = Arc::new(ScriptedChild {
        answers: Mutex::new(
            [
                line(State::Allowed, Some(0), app),
                line(State::Unknown, Some(-600), app),
                line(State::Unknown, Some(-1), app),
                line(State::Unknown, Some(-600), app),
                // `tccutil reset`: System Events is running and nothing is
                // granted any more.
                line(State::NotAsked, Some(-1744), app),
                line(State::Unknown, Some(-600), app),
                line(State::Allowed, Some(0), app),
                line(
                    State::Unknown,
                    Some(-600),
                    "/Apps/Renamed.app/Contents/MacOS/vrelay",
                ),
            ]
            .into(),
        ),
        runs: Default::default(),
    });
    let (asker, _release) = BlockingAsker::new();
    let check = agent_check(
        cfg.dir.clone(),
        cfg.home.clone(),
        asker,
        child,
        Arc::new(|| 1000),
        Arc::new(|_: &str| {}),
    );
    let again: crate::link::ReadAgain = Arc::new(|| {});
    // (the answer, and whether the report marks it as remembered)
    let read = || {
        let r = check(&again);
        let st = r
            .items
            .iter()
            .find(|(s, _)| *s == Service::AppleScript)
            .unwrap()
            .1;
        (st, r.applescript_remembered)
    };
    assert_eq!(read(), (State::Allowed, false));
    assert_eq!(read(), (State::Allowed, true), "-600: remembered");
    assert_eq!(read(), (State::Unknown, false), "another error");
    assert_eq!(read(), (State::Allowed, true), "-600 again");
    assert_eq!(read(), (State::NotAsked, false), "reset: a real answer");
    assert_eq!(read(), (State::Unknown, false), "-600: nothing to remember");
    assert_eq!(read(), (State::Allowed, false), "granted again");
    assert_eq!(read(), (State::Unknown, false), "a different app");
}

#[test]
fn login_offer_only_on_a_terminal() {
    let mut out = Vec::new();
    assert!(!offer_after_login(false, &mut NoInput, &mut out));
    assert!(out.is_empty());
    for (answer, want) in [("\n", true), ("y\n", true), ("n\n", false), ("", false)] {
        let mut out = Vec::new();
        let got = offer_after_login(true, &mut Cursor::new(answer), &mut out);
        assert_eq!(got, want, "{answer:?}");
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "Set up macOS permissions now? [Y/n] "
        );
    }
}

#[test]
fn mcp_has_no_permission_tool() {
    let names: Vec<String> = crate::mcp::tools()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_lowercase())
        .collect();
    assert!(!names.is_empty());
    assert!(names.iter().all(|n| !n.contains("permission")), "{names:?}");
}

// ---- `--report` and `--ask`, for the setup window ----

fn lines(v: &Value) -> Vec<(String, String)> {
    v["services"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["service"].as_str().unwrap().to_string(),
                e["status"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

const WINDOW_KEYS: [&str; 7] = [
    "full_disk_access",
    "desktop_folder",
    "documents_folder",
    "downloads_folder",
    "automation",
    "accessibility",
    "screen_recording",
];

#[test]
fn report_maps_every_service_and_state_and_nudges_once() {
    let agent = FakeAgent::new(|now| {
        Some(report_with(now - 3, |s| match s {
            Service::FullDiskAccess => State::Allowed,
            Service::Desktop => State::NotAllowed,
            Service::Documents => State::NotAsked,
            Service::Downloads => State::Unknown,
            Service::AppleScript => State::Allowed,
            Service::Accessibility => State::NotAllowed,
            Service::ScreenRecording => State::NotAsked,
        }))
    });
    let line = report_json(&agent, &|| 5000).unwrap();
    assert!(!line.contains('\n'), "{line}");
    let v: Value = serde_json::from_str(&line).unwrap();
    let got = lines(&v);
    let want: Vec<(String, String)> = [
        ("full_disk_access", "granted"),
        ("desktop_folder", "denied"),
        ("documents_folder", "not_determined"),
        ("downloads_folder", "unknown"),
        ("automation", "granted"),
        ("accessibility", "denied"),
        ("screen_recording", "not_determined"),
    ]
    .iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect();
    assert_eq!(got, want);
    assert_eq!(
        v["responsible_path"],
        "/Users/me/.local/share/vrelay/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay"
    );
    assert_eq!(agent.nudges.get(), 1);
}

#[test]
fn report_is_all_unknown_when_stale_or_missing() {
    // Ten seconds old still counts; eleven does not.
    for (age, fresh) in [(0, true), (10, true), (11, false), (170, false)] {
        let agent = FakeAgent::new(move |now| Some(report_with(now - age, |_| State::Allowed)));
        let v: Value = serde_json::from_str(&report_json(&agent, &|| 5000).unwrap()).unwrap();
        let want = if fresh { "granted" } else { "unknown" };
        let got = lines(&v);
        assert_eq!(got.len(), 7, "{age}");
        assert!(got.iter().all(|(_, st)| st == want), "{age}: {got:?}");
        // The path stays: only the statuses are in doubt.
        assert!(v.get("responsible_path").is_some(), "{age}");
    }
    // None at all: every key is still there.
    let agent = FakeAgent::new(|_| None);
    let v: Value = serde_json::from_str(&report_json(&agent, &|| 5000).unwrap()).unwrap();
    let got = lines(&v);
    assert_eq!(
        got.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(),
        WINDOW_KEYS
    );
    assert!(got.iter().all(|(_, st)| st == "unknown"));
    assert!(v.get("responsible_path").is_none());
    // A report from the future is not stale.
    let agent = FakeAgent::new(|now| Some(report_with(now + 2, |_| State::NotAsked)));
    let v: Value = serde_json::from_str(&report_json(&agent, &|| 5000).unwrap()).unwrap();
    assert!(lines(&v).iter().all(|(_, st)| st == "not_determined"));
}

#[test]
fn report_does_not_wait_for_the_new_read() {
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::Allowed)));
    let clock = Clock::at(5000);
    report_json(&agent, &|| clock.now()).unwrap();
    // Nothing slept, and the report was read once, right after the nudge.
    assert_eq!(clock.mono(), Duration::from_secs(5000));
    assert_eq!(agent.polls.get(), 1);
}

#[test]
fn report_and_ask_exit_1_when_the_agent_is_not_running() {
    let mut agent = FakeAgent::new(|now| Some(report_with(now, |_| State::Allowed)));
    agent.running = false;
    let f = report_json(&agent, &|| 5000).unwrap_err();
    assert_eq!((f.code, f.message.as_str()), (1, NOT_RUNNING));
    assert_eq!(agent.nudges.get(), 0);

    let (_root, cfg) = setup("ask-not-running", &["~"]);
    let clock = Clock::at(5000);
    let f = ask_one(
        &cfg.dir,
        &agent,
        "automation",
        &|| clock.now(),
        &|| clock.mono(),
        &|d| clock.sleep(d),
        &|| None,
    )
    .unwrap_err();
    assert_eq!((f.code, f.message.as_str()), (1, NOT_RUNNING));
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
}

#[test]
fn ask_writes_one_item_and_returns_when_handled() {
    for (key, item) in [
        ("desktop_folder", "desktop"),
        ("documents_folder", "documents"),
        ("downloads_folder", "downloads"),
        ("automation", "applescript"),
        ("accessibility", "accessibility"),
    ] {
        let (_root, cfg) = setup(&format!("ask-{key}"), &["~"]);
        let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::NotAsked)))
            .answering(&cfg.dir, 3);
        let clock = Clock::at(5000);
        ask_one(
            &cfg.dir,
            &agent,
            key,
            &|| clock.now(),
            &|| clock.mono(),
            &|d| clock.sleep(d),
            &|| None,
        )
        .unwrap();
        // Exactly the one item was asked, with one nudge.
        assert_eq!(request_items(&cfg.dir), vec![item.to_string()], "{key}");
        assert_eq!(agent.nudges.get(), 1, "{key}");
        // It returned once the report named the request, not before.
        assert_eq!(clock.mono(), Duration::from_secs(5003), "{key}");
    }
}

#[test]
fn ask_times_out_after_120_seconds_with_exit_2() {
    let (_root, cfg) = setup("ask-timeout", &["~"]);
    // An agent that never says it handled the request.
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::NotAsked)));
    let clock = Clock::at(5000);
    let f = ask_one(
        &cfg.dir,
        &agent,
        "documents_folder",
        &|| clock.now(),
        &|| clock.mono(),
        &|d| clock.sleep(d),
        &|| None,
    )
    .unwrap_err();
    assert_eq!(f.code, 2);
    assert_eq!(f.message, "vrelay didn't take the request in time");
    assert_eq!(clock.mono(), Duration::from_secs(5000 + WAIT_SECS));
    // The request was withdrawn: nothing is left for the agent to ask later.
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
    // A report that names some other request is not the answer.
    let (_root, cfg) = setup("ask-other-id", &["~"]);
    let agent = FakeAgent::new(|now| {
        let mut r = report_with(now, |_| State::Allowed);
        r.handled = Some("0000000000000000".into());
        Some(r)
    });
    let clock = Clock::at(5000);
    let f = ask_one(
        &cfg.dir,
        &agent,
        "automation",
        &|| clock.now(),
        &|| clock.mono(),
        &|d| clock.sleep(d),
        &|| None,
    )
    .unwrap_err();
    assert_eq!(f.code, 2);
}

#[test]
fn ask_refuses_unknown_and_unaskable_keys_with_exit_64() {
    let (_root, cfg) = setup("ask-bad-key", &["~"]);
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::NotAsked)));
    let clock = Clock::at(5000);
    for key in [
        "full_disk_access",
        "screen_recording",
        "desktop",
        "applescript",
        "camera",
        "",
        "desktop_folder,automation",
    ] {
        let f = ask_one(
            &cfg.dir,
            &agent,
            key,
            &|| clock.now(),
            &|| clock.mono(),
            &|d| clock.sleep(d),
            &|| None,
        )
        .unwrap_err();
        assert_eq!(f.code, 64, "{key:?}");
        assert!(!f.message.contains('\n'), "{key:?}");
    }
    // Nothing was written, nobody was nudged, no time passed.
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
    assert_eq!(agent.nudges.get(), 0);
    assert_eq!(clock.mono(), Duration::from_secs(5000));
}

/// A process of its own for `status.json` to name as the agent, which does
/// nothing but take signals as `traps` says.
struct StandIn {
    dir: PathBuf,
    process: std::process::Child,
}

impl StandIn {
    fn start(dir: &Path, traps: &str) -> StandIn {
        let ready = dir.join("ready");
        let script = format!(
            "{traps}; echo ready > {}; while :; do sleep 0.05; done",
            ready.display()
        );
        let agent = StandIn {
            dir: dir.to_path_buf(),
            process: std::process::Command::new("/bin/sh")
                .args(["-c", &script])
                .spawn()
                .unwrap(),
        };
        let end = std::time::Instant::now() + Duration::from_secs(60);
        while !ready.exists() {
            assert!(
                std::time::Instant::now() < end,
                "the stand-in never set its traps"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        agent
    }
    /// Writes `status.json` with this report, as `vrelay run` does.
    fn writes(&self, r: &Report) {
        let pid = self.process.id();
        let body = serde_json::json!({
            "state": "connected", "updated_unix": crate::state::now_unix(), "pid": pid,
            "pid_start": crate::proc::process_start(pid as i32).unwrap(),
            "sigusr1_reads_permissions": true,
            "permissions": r.to_json(),
        });
        crate::state::write_private(
            &crate::state::status_path(&self.dir),
            body.to_string().as_bytes(),
        )
        .unwrap();
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// Runs `command` against a [`StandIn`] whose report from just before it took
/// the request is the only one for some seconds; then it has handled it. On
/// any clock but the agent's own, that report looks like a new one that
/// doesn't name the request, and the command gives up.
fn with_a_slow_agent(name: &str, command: impl FnOnce(&Config)) {
    use crate::state::{now_unix, uptime};
    let (_root, cfg) = setup(name, &["~"]);
    let agent = StandIn::start(&cfg.dir, "trap : USR1 HUP");
    let report = || {
        let mut r = report_with(now_unix(), |_| State::NotAsked);
        r.began = Some(uptime());
        r
    };
    agent.writes(&report());
    std::thread::scope(|s| {
        s.spawn(|| {
            let end = std::time::Instant::now() + Duration::from_secs(60);
            let request = loop {
                if let Ok(bytes) = std::fs::read(cfg.dir.join(REQUEST_FILE)) {
                    break serde_json::from_slice::<Value>(&bytes).unwrap();
                }
                assert!(std::time::Instant::now() < end, "no request came");
                std::thread::sleep(Duration::from_millis(10));
            };
            agent.writes(&report());
            std::fs::remove_file(cfg.dir.join(REQUEST_FILE)).unwrap();
            std::thread::sleep(Duration::from_millis(2500));
            let mut r = report();
            r.handled = Some(request["id"].as_str().unwrap().to_string());
            agent.writes(&r);
        });
        command(&cfg);
    });
}

#[test]
fn ask_tells_a_late_report_by_the_agents_own_clock() {
    let _flag = STOP_FLAG.lock().unwrap_or_else(|e| e.into_inner());
    with_a_slow_agent("ask-clock", |cfg| {
        ask_agent(&cfg.dir, "desktop_folder").unwrap();
    });
}

#[test]
fn the_terminal_flow_tells_a_late_report_by_the_agents_own_clock() {
    with_a_slow_agent("flow-clock", |cfg| {
        let mut out = Vec::new();
        run(
            cfg,
            true,
            &mut Cursor::new(FOLDERS_ONLY),
            &mut out,
            &FakeOpener::default(),
            &Stop::never(),
        )
        .unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(!out.contains("couldn't ask"), "{out}");
        assert!(out.contains("Desktop"), "{out}");
    });
}

/// Through the real signal path: `--report` sends the permissions-only
/// read-again signal (`SIGUSR1`) to an agent that handles it, and never
/// `SIGHUP` (which also reloads the rules) to one that does.
#[test]
fn report_sends_sigusr1_not_sighup() {
    use crate::state::now_unix;
    let root = test_dir("perm-report-signal");
    let dir = root.join("state");
    std::fs::create_dir_all(&dir).unwrap();
    let sig = dir.join("sig");
    let traps = format!(
        "trap 'echo usr1 > {p}' USR1; trap 'echo hup > {p}' HUP",
        p = sig.display()
    );
    let agent = StandIn::start(&dir, &traps);
    let now = now_unix();
    agent.writes(&report_with(now, |_| State::Allowed));

    // Read at the instant the report is dated: by the real clock, a busy Mac
    // could take the report past its 10 s freshness before reading it.
    let line = report_json(&SystemStatus { dir: &dir }, &move || now).unwrap();
    let v: Value = serde_json::from_str(&line).unwrap();
    assert!(lines(&v).iter().all(|(_, st)| st == "granted"), "{line}");
    let end = std::time::Instant::now() + Duration::from_secs(10);
    let mut seen = String::new();
    while seen.is_empty() && std::time::Instant::now() < end {
        seen = std::fs::read_to_string(&sig).unwrap_or_default();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(seen.trim(), "usr1");
}

/// An agent that takes the request (removes the file) at `take_at`, is asking
/// about it from `visible_from` (a report shows it only from then) until
/// `handled_at` (never, if `None`), and then names the request in
/// `handled_recent` (and not in `handled`, which says another one). It stops
/// running at `die_at`. A `stranger` takes the request off the disk but
/// reports another dialog (Documents, or `since` as set), as an agent too old
/// to name the request does. Until `visible_from` its report is one read
/// before it took the request (`checked_at` is no later than that), and so is
/// every report of a `stuck` one, whose reads stopped landing. It loses what
/// it took at `loses_at`: from then its reports name nothing.
struct ScriptedAgent {
    dir: PathBuf,
    take_at: u64,
    visible_from: u64,
    handled_at: Option<u64>,
    die_at: Option<u64>,
    stranger: bool,
    since: Option<u64>,
    stuck: bool,
    loses_at: Option<u64>,
    taken: RefCell<Option<(String, Vec<Service>)>>,
    nudges: Cell<u32>,
}

impl ScriptedAgent {
    fn new(dir: &Path, take_at: u64, handled_at: Option<u64>) -> ScriptedAgent {
        ScriptedAgent {
            dir: dir.to_path_buf(),
            take_at,
            visible_from: take_at,
            handled_at,
            die_at: None,
            stranger: false,
            since: None,
            stuck: false,
            loses_at: None,
            taken: RefCell::new(None),
            nudges: Cell::new(0),
        }
    }
}

impl AgentStatus for ScriptedAgent {
    fn running(&self, now: u64) -> bool {
        self.die_at.is_none_or(|d| now < d)
    }
    fn nudge(&self, _now: u64) -> bool {
        self.nudges.set(self.nudges.get() + 1);
        true
    }
    fn permissions(&self, now: u64) -> Option<Report> {
        let mut r = report_with(now, |_| State::NotAsked);
        if now >= self.take_at && self.taken.borrow().is_none() {
            if let Ok(bytes) = std::fs::read(self.dir.join(REQUEST_FILE)) {
                let v: Value = serde_json::from_slice(&bytes).unwrap();
                let items = v["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|k| Service::from_key(k.as_str().unwrap()))
                    .collect();
                *self.taken.borrow_mut() = Some((v["id"].as_str().unwrap().to_string(), items));
                std::fs::remove_file(self.dir.join(REQUEST_FILE)).unwrap();
            }
        }
        if let Some((id, items)) = &*self.taken.borrow() {
            if self.stuck || now < self.visible_from {
                r.checked_at = self.take_at;
                r.began = Some(Duration::from_secs(self.take_at) - Duration::from_nanos(1));
            }
            if self.loses_at.is_some_and(|l| now >= l) {
                return Some(r);
            }
            if self.handled_at.is_some_and(|h| now >= h) {
                r.handled = Some("ffffffffffffffff".into());
                r.handled_recent = vec![id.clone(), "ffffffffffffffff".into()];
            } else if now >= self.visible_from {
                r.asking = Some(privacy::AskingNow {
                    id: (!self.stranger && self.since.is_none()).then(|| id.clone()),
                    items: if self.stranger {
                        vec![Service::Documents]
                    } else {
                        items.clone()
                    },
                    since: self.since.unwrap_or(self.take_at),
                });
            }
        }
        Some(r)
    }
}

fn ask_with(
    cfg: &Config,
    agent: &dyn AgentStatus,
    key: &str,
    clock: &Clock,
) -> Result<(), crate::permissions::Failure> {
    ask_one(
        &cfg.dir,
        agent,
        key,
        &|| clock.now(),
        &|| clock.mono(),
        &|d| clock.sleep(d),
        &|| None,
    )
}

#[test]
fn ask_withdraws_a_request_nobody_took_and_only_ours() {
    let (_root, cfg) = setup("ask-withdraw", &["~"]);
    // Another dialog keeps the agent busy for ever: nothing takes it.
    let agent = ScriptedAgent::new(&cfg.dir, u64::MAX, None);
    let clock = Clock::at(5000);
    let f = ask_with(&cfg, &agent, "desktop_folder", &clock).unwrap_err();
    assert_eq!(f.code, 2);
    assert_eq!(f.message, "vrelay didn't take the request in time");
    assert_eq!(clock.mono(), Duration::from_secs(5000 + WAIT_SECS));
    assert!(!cfg.dir.join(REQUEST_FILE).exists(), "left for the agent");

    // The withdrawal only removes a file that holds this id.
    let mine = write_request(&cfg.dir, &[Service::Desktop], 6000).unwrap();
    assert!(!withdraw_request(&cfg.dir, "0000000000000000"));
    assert!(cfg.dir.join(REQUEST_FILE).exists());
    assert!(withdraw_request(&cfg.dir, &mine));
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
    assert!(!withdraw_request(&cfg.dir, &mine));
}

#[test]
fn ask_waits_on_while_the_agent_is_asking() {
    // Taken after 100 s, answered after 300 s: past the 120 s a request that
    // nobody took gets.
    let (_root, cfg) = setup("ask-asking", &["~"]);
    let agent = ScriptedAgent::new(&cfg.dir, 5100, Some(5300));
    let clock = Clock::at(5000);
    ask_with(&cfg, &agent, "automation", &clock).unwrap();
    assert_eq!(clock.mono(), Duration::from_secs(5300));
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
    // The id was found in the recent list although `handled` names another.
    assert_eq!(agent.nudges.get(), 1);
}

#[test]
fn ask_gives_up_on_an_unanswered_dialog_after_600_seconds() {
    let (_root, cfg) = setup("ask-cap", &["~"]);
    let agent = ScriptedAgent::new(&cfg.dir, 5010, None);
    let clock = Clock::at(5000);
    let f = ask_with(&cfg, &agent, "accessibility", &clock).unwrap_err();
    assert_eq!(f.code, 2);
    assert_eq!(f.message, "the macOS question wasn't answered");
    assert_eq!(clock.mono(), Duration::from_secs(5000 + ASKING_CAP_SECS));
}

#[test]
fn ask_exits_1_when_the_agent_stops_while_waiting() {
    let (_root, cfg) = setup("ask-dies", &["~"]);
    let mut agent = ScriptedAgent::new(&cfg.dir, u64::MAX, None);
    agent.die_at = Some(5005);
    let clock = Clock::at(5000);
    let f = ask_with(&cfg, &agent, "documents_folder", &clock).unwrap_err();
    assert_eq!((f.code, f.message.as_str()), (1, NOT_RUNNING));
    assert_eq!(clock.mono(), Duration::from_secs(5005));
    // And it took its request back.
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
    // The same while it is asking.
    let mut agent = ScriptedAgent::new(&cfg.dir, 5001, None);
    agent.die_at = Some(5010);
    let clock = Clock::at(5000);
    let f = ask_with(&cfg, &agent, "documents_folder", &clock).unwrap_err();
    assert_eq!(f.code, 1);
}

#[test]
fn ask_leaves_a_waiting_request_alone_with_exit_75() {
    let (_root, cfg) = setup("ask-busy", &["~"]);
    let other = write_request(&cfg.dir, &[Service::AppleScript], 5000).unwrap();
    let agent = ScriptedAgent::new(&cfg.dir, u64::MAX, None);
    let clock = Clock::at(5100);
    let f = ask_with(&cfg, &agent, "desktop_folder", &clock).unwrap_err();
    assert_eq!(
        (f.code, f.message.as_str()),
        (75, "another permission request is waiting")
    );
    assert_eq!(agent.nudges.get(), 0);
    assert_eq!(clock.mono(), Duration::from_secs(5100));
    assert_eq!(request_items(&cfg.dir), vec!["applescript".to_string()]);
    let v: Value =
        serde_json::from_slice(&std::fs::read(cfg.dir.join(REQUEST_FILE)).unwrap()).unwrap();
    assert_eq!(v["id"], other.as_str());

    // One the agent would drop unread (older than 300 s) is replaced, as is
    // a damaged file.
    let clock = Clock::at(5301);
    let agent = ScriptedAgent::new(&cfg.dir, 5302, Some(5303));
    ask_with(&cfg, &agent, "desktop_folder", &clock).unwrap();
    std::fs::write(cfg.dir.join(REQUEST_FILE), b"{not json").unwrap();
    let clock = Clock::at(6000);
    let agent = ScriptedAgent::new(&cfg.dir, 6001, Some(6002));
    ask_with(&cfg, &agent, "desktop_folder", &clock).unwrap();
}

#[test]
fn ask_exits_74_when_the_request_cannot_be_written() {
    let (_root, cfg) = setup("ask-unwritable", &["~"]);
    // A folder where the file goes: the rename cannot replace it.
    std::fs::create_dir(cfg.dir.join(REQUEST_FILE)).unwrap();
    std::fs::write(cfg.dir.join(REQUEST_FILE).join("x"), b"x").unwrap();
    let agent = ScriptedAgent::new(&cfg.dir, 0, Some(0));
    let clock = Clock::at(5000);
    let f = ask_with(&cfg, &agent, "desktop_folder", &clock).unwrap_err();
    assert_eq!(f.code, 74);
    assert!(
        f.message.starts_with("couldn't write the request: ") && !f.message.contains('\n'),
        "{}",
        f.message
    );
    assert_eq!(agent.nudges.get(), 0);
}

#[test]
fn the_terminal_flow_finds_its_id_among_the_recent_ones() {
    let (_root, cfg) = setup("recent-terminal", &["~"]);
    let mut agent = FakeAgent::new(|now| {
        Some(report_with(now, |s| {
            if s == Service::FullDiskAccess {
                State::NotAsked
            } else {
                State::Allowed
            }
        }))
    })
    .answering(&cfg.dir, 3);
    agent.recent_only = true;
    let opener = FakeOpener::default();
    let clock = Clock::at(1000);
    let mut input = Cursor::new("\nn\nn\nn\nn\n");
    let (r, out) = run_flow(&cfg, true, &mut input, &agent, &opener, &clock);
    r.unwrap();
    // It saw the answer after three seconds, and did not wait out the 120.
    assert!(!out.contains(TIMEOUT), "{out}");
    assert!(clock.mono() < Duration::from_secs(1000 + WAIT_SECS));
}

#[test]
fn was_handled_reads_the_recent_list_and_an_older_agents_single_id() {
    let mut r = report_with(1, |_| State::Allowed);
    r.handled = Some("b".into());
    r.handled_recent = vec!["a".into(), "b".into()];
    assert!(r.was_handled("a") && r.was_handled("b") && !r.was_handled("c"));
    // An older agent writes only `handled`.
    r.handled_recent.clear();
    assert!(r.was_handled("b") && !r.was_handled("a"));
}

#[test]
fn the_agent_remembers_the_last_eight_requests() {
    let (_root, cfg) = setup("recent-eight", &["~"]);
    let (asker, _release) = BlockingAsker::new();
    let asking = Arc::new(Asking::default());
    let (done_tx, done) = std::sync::mpsc::channel();
    let mut ids = Vec::new();
    for i in 0..10u64 {
        ids.push(write_request(&cfg.dir, &[Service::Desktop], 1000 + i).unwrap());
        read_at(&asking, &cfg, &asker, 1000 + i, &done_tx);
        done.recv_timeout(Duration::from_secs(5)).expect("done");
    }
    let r = read_at(&asking, &cfg, &asker, 1100, &done_tx);
    assert_eq!(r.handled_recent, ids[2..].to_vec());
    assert_eq!(r.handled.as_deref(), ids.last().map(String::as_str));
    // It goes through status.json's format and back.
    assert_eq!(privacy::Report::from_json(&r.to_json()), Some(r));
}

#[test]
fn ask_taken_at_the_last_moment_is_waited_for_not_given_up_on() {
    // The agent took it at 5100 but no report shows it asking until 5150, past
    // the 120 s a request nobody took gets: the withdrawal finds the file gone,
    // so the wait goes on, and the answer at 5300 is the result.
    let (_root, cfg) = setup("ask-late", &["~"]);
    let mut agent = ScriptedAgent::new(&cfg.dir, 5100, Some(5300));
    agent.visible_from = 5150;
    let clock = Clock::at(5000);
    ask_with(&cfg, &agent, "desktop_folder", &clock).unwrap();
    assert_eq!(clock.mono(), Duration::from_secs(5300));
    // The 600 s cap still applies to a dialog that is never answered, whether
    // or not a report ever showed it.
    for (name, visible_from) in [("ask-late-seen", 5150), ("ask-late-unseen", u64::MAX)] {
        let (_root, cfg) = setup(name, &["~"]);
        let mut agent = ScriptedAgent::new(&cfg.dir, 5100, None);
        agent.visible_from = visible_from;
        let clock = Clock::at(5000);
        let f = ask_with(&cfg, &agent, "desktop_folder", &clock).unwrap_err();
        assert_eq!(f.code, 2, "{name}");
        assert_eq!(f.message, "the macOS question wasn't answered", "{name}");
        assert_eq!(
            clock.mono(),
            Duration::from_secs(5000 + ASKING_CAP_SECS),
            "{name}"
        );
    }
}

#[test]
fn another_dialog_does_not_hold_ask_for_600_seconds() {
    // Our request is gone from the file (dropped), and the dialog on screen is
    // for another service, or for the same one begun before this request. A
    // report read since then settles it; if the reads stopped landing, the 120
    // seconds do.
    for (name, stranger, since) in [
        ("ask-stranger", true, None),
        ("ask-older", false, Some(4000)),
    ] {
        for (stuck, code, message, until) in [
            (false, 3, LOST, 5010),
            (
                true,
                2,
                "vrelay didn't take the request in time",
                5000 + TAKE_SECS,
            ),
        ] {
            let name = format!("{name}-{stuck}");
            let (_root, cfg) = setup(&name, &["~"]);
            let mut agent = ScriptedAgent::new(&cfg.dir, 5010, None);
            agent.stranger = stranger;
            agent.since = since;
            agent.stuck = stuck;
            let clock = Clock::at(5000);
            let f = ask_with(&cfg, &agent, "desktop_folder", &clock).unwrap_err();
            assert_eq!((f.code, f.message.as_str()), (code, message), "{name}");
            assert_eq!(clock.mono(), Duration::from_secs(until), "{name}");
        }
    }
    // Our own dialog, whichever report first shows it, is recognised.
    let (_root, cfg) = setup("ask-own", &["~"]);
    let agent = ScriptedAgent::new(&cfg.dir, 5010, Some(5200));
    let clock = Clock::at(5000);
    ask_with(&cfg, &agent, "desktop_folder", &clock).unwrap();
}

#[test]
fn creating_a_request_never_replaces_a_waiting_one() {
    let (_root, cfg) = setup("create", &["~"]);
    let dir = &cfg.dir;
    // Eight at once: one wins, the rest are told it is busy.
    let barrier = Arc::new(std::sync::Barrier::new(8));
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let (dir, barrier) = (dir.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                create_request(&dir, &[Service::Desktop], 5000)
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    let winners: Vec<&String> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
    assert_eq!(winners.len(), 1, "{results:?}");
    assert_eq!(
        results
            .iter()
            .filter(|r| **r == Err(CreateError::Busy))
            .count(),
        7,
        "{results:?}"
    );
    // The file is the winner's, mode 0600, and no temporary file is left.
    let v: Value = serde_json::from_slice(&std::fs::read(dir.join(REQUEST_FILE)).unwrap()).unwrap();
    assert_eq!(v["id"], winners[0].as_str());
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(dir.join(REQUEST_FILE))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
    let names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
    // Still busy a little later, but not once it is old enough to be dropped.
    assert_eq!(
        create_request(dir, &[Service::Documents], 5000 + REQUEST_MAX_AGE_SECS),
        Err(CreateError::Busy)
    );
    let fresh = create_request(dir, &[Service::Documents], 5001 + REQUEST_MAX_AGE_SECS).unwrap();
    assert_ne!(&fresh, winners[0]);
    assert_eq!(request_items(dir), vec!["documents".to_string()]);
    // A damaged file is replaced too.
    std::fs::write(dir.join(REQUEST_FILE), b"{not json").unwrap();
    create_request(dir, &[Service::Downloads], 6000).unwrap();
    assert_eq!(request_items(dir), vec!["downloads".to_string()]);
    // And a folder in its place cannot be: that is a failure, not "busy".
    std::fs::remove_file(dir.join(REQUEST_FILE)).unwrap();
    std::fs::create_dir(dir.join(REQUEST_FILE)).unwrap();
    std::fs::write(dir.join(REQUEST_FILE).join("x"), b"x").unwrap();
    assert!(matches!(
        create_request(dir, &[Service::Desktop], 7000),
        Err(CreateError::Failed(_))
    ));
}

#[test]
fn the_terminal_flow_will_not_replace_a_waiting_request() {
    let (_root, cfg) = setup("terminal-busy", &["~"]);
    let other = write_request(&cfg.dir, &[Service::AppleScript], 1000).unwrap();
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::NotAsked)));
    let opener = FakeOpener::default();
    let clock = Clock::at(1001);
    let mut input = Cursor::new("\nn\nn\nn\nn\n");
    let (r, _out) = run_flow(&cfg, true, &mut input, &agent, &opener, &clock);
    let err = r.unwrap_err();
    assert!(
        err.starts_with("another permission request is waiting"),
        "{err}"
    );
    assert_eq!(agent.nudges.get(), 0);
    let v: Value =
        serde_json::from_slice(&std::fs::read(cfg.dir.join(REQUEST_FILE)).unwrap()).unwrap();
    assert_eq!(v["id"], other.as_str());
}

#[test]
fn ask_taken_back_when_stopped() {
    for (code, name) in [(130, "ask-int"), (143, "ask-term"), (129, "ask-hup")] {
        let (_root, cfg) = setup(name, &["~"]);
        let agent = ScriptedAgent::new(&cfg.dir, u64::MAX, None);
        let clock = Clock::at(5000);
        let f = ask_one(
            &cfg.dir,
            &agent,
            "documents_folder",
            &|| clock.now(),
            &|| clock.mono(),
            &|d| clock.sleep(d),
            &|| (clock.mono() >= Duration::from_secs(5003)).then_some(code),
        )
        .unwrap_err();
        assert_eq!(f.code, code);
        assert_eq!(clock.mono(), Duration::from_secs(5003));
        assert!(!cfg.dir.join(REQUEST_FILE).exists(), "left for the agent");
    }
    // Another command's request, written after ours was taken, is not touched.
    let (_root, cfg) = setup("ask-stopped-other", &["~"]);
    let agent = ScriptedAgent::new(&cfg.dir, u64::MAX, None);
    let clock = Clock::at(5000);
    let dir = cfg.dir.clone();
    let other = RefCell::new(None);
    let f = ask_one(
        &cfg.dir,
        &agent,
        "documents_folder",
        &|| clock.now(),
        &|| clock.mono(),
        &|d| clock.sleep(d),
        &|| {
            (clock.mono() >= Duration::from_secs(5002)).then(|| {
                // Ours is replaced by another command's before the stop.
                *other.borrow_mut() = Some(write_request(&dir, &[Service::Desktop], 5002).unwrap());
                143
            })
        },
    )
    .unwrap_err();
    assert_eq!(f.code, 143);
    let v: Value =
        serde_json::from_slice(&std::fs::read(cfg.dir.join(REQUEST_FILE)).unwrap()).unwrap();
    assert_eq!(v["id"], other.borrow().as_ref().unwrap().as_str());
}

/// Held by a test that sets the real stop flag ([`stop_exit_code`]), which the
/// whole test process shares, or that runs a command which reads it.
static STOP_FLAG: Mutex<()> = Mutex::new(());

/// The real signal path: `SIGTERM` after `catch_stop_signals` sets the flag
/// the command reads (143), and does not end the process.
#[test]
fn a_stop_signal_sets_the_exit_code_instead_of_ending_the_process() {
    let _flag = STOP_FLAG.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(stop_exit_code(), None);
    catch_stop_signals();
    // SAFETY: a signal to this process, which now has a handler for it.
    unsafe {
        libc::raise(libc::SIGTERM);
    }
    assert_eq!(stop_exit_code(), Some(143));
    reset_stop_signals();
    assert_eq!(stop_exit_code(), None);
}

// ---- the terminal flow takes its request back ----

/// Input that says yes to the folders and no to the rest.
const FOLDERS_ONLY: &str = "\nn\nn\nn\nn\n";

fn no_request(cfg: &Config) {
    assert!(
        !cfg.dir.join(REQUEST_FILE).exists(),
        "the request was left for the agent"
    );
}

/// A writer that fails once the text contains `marker`.
struct FailsAt {
    marker: &'static str,
    seen: String,
}

impl Write for FailsAt {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.seen.push_str(&String::from_utf8_lossy(b));
        if self.seen.contains(self.marker) {
            return Err(std::io::Error::other("closed"));
        }
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

use std::io::Write;

#[test]
fn a_failed_nudge_takes_the_request_back() {
    let (_root, cfg) = setup("flow-nudge", &["~"]);
    let mut agent = FakeAgent::new(|now| Some(report_with(now, |_| State::NotAsked)));
    agent.nudge_fails = true;
    let clock = Clock::at(1000);
    let mut input = Cursor::new(FOLDERS_ONLY);
    let (r, _) = run_flow(
        &cfg,
        true,
        &mut input,
        &agent,
        &FakeOpener::default(),
        &clock,
    );
    assert_eq!(r.unwrap_err(), NOT_RUNNING);
    no_request(&cfg);
    // So the retry is not told another request is waiting.
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::NotAsked)));
    let mut input = Cursor::new(FOLDERS_ONLY);
    let (r, out) = run_flow(
        &cfg,
        true,
        &mut input,
        &agent,
        &FakeOpener::default(),
        &clock,
    );
    r.unwrap();
    assert!(out.ends_with(&format!("{TIMEOUT}\n")), "{out}");
}

#[test]
fn a_failed_write_to_the_terminal_takes_the_request_back() {
    let (_root, cfg) = setup("flow-write", &["~"]);
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::NotAsked)));
    let clock = Clock::at(1000);
    let mut out = FailsAt {
        marker: "Answer the questions",
        seen: String::new(),
    };
    let mut input = Cursor::new(FOLDERS_ONLY);
    let r = run_with(
        &cfg,
        true,
        &mut input,
        &mut out,
        &FakeOpener::default(),
        &agent,
        &|| clock.now(),
        &|| clock.mono(),
        &|d| clock.sleep(d),
        &Stop::never(),
    );
    assert!(r.unwrap_err().starts_with("write to the terminal"));
    no_request(&cfg);
}

#[test]
fn a_request_nobody_took_is_taken_back_when_the_wait_ends() {
    let (_root, cfg) = setup("flow-untaken", &["~"]);
    // Busy with another dialog: nothing takes it in the 120 s.
    let agent = ScriptedAgent::new(&cfg.dir, u64::MAX, None);
    let clock = Clock::at(1000);
    let mut input = Cursor::new(FOLDERS_ONLY);
    let (r, out) = run_flow(
        &cfg,
        true,
        &mut input,
        &agent,
        &FakeOpener::default(),
        &clock,
    );
    r.unwrap();
    assert!(out.ends_with(&format!("{TIMEOUT}\n")), "{out}");
    no_request(&cfg);
}

/// The agent takes the request, another command then writes its own, and
/// nobody answers (or the person stops this): ours is the agent's, theirs
/// is not ours.
#[test]
fn a_request_the_agent_took_is_left_alone() {
    struct TakesThenAnother {
        inner: ScriptedAgent,
        other: RefCell<Option<String>>,
    }
    impl AgentStatus for TakesThenAnother {
        fn running(&self, now: u64) -> bool {
            self.inner.running(now)
        }
        fn nudge(&self, now: u64) -> bool {
            self.inner.nudge(now)
        }
        fn permissions(&self, now: u64) -> Option<Report> {
            let r = self.inner.permissions(now);
            if self.inner.taken.borrow().is_some() && self.other.borrow().is_none() {
                let id = write_request(&self.inner.dir, &[Service::AppleScript], now).unwrap();
                *self.other.borrow_mut() = Some(id);
            }
            r
        }
    }
    let on_disk = |cfg: &Config| -> String {
        let v: Value =
            serde_json::from_slice(&std::fs::read(cfg.dir.join(REQUEST_FILE)).unwrap()).unwrap();
        v["id"].as_str().unwrap().to_string()
    };
    // Unanswered to the end of the wait, and stopped part of the way.
    for (name, stop_at) in [
        ("flow-taken-timeout", None),
        ("flow-taken-stopped", Some(1010)),
    ] {
        let (_root, cfg) = setup(name, &["~"]);
        let agent = TakesThenAnother {
            inner: ScriptedAgent::new(&cfg.dir, 1001, None),
            other: RefCell::new(None),
        };
        let clock = Clock::at(1000);
        let mut input = Cursor::new(FOLDERS_ONLY);
        let code =
            |c: &Clock| stop_at.and_then(|t| (c.mono() >= Duration::from_secs(t)).then_some(143));
        let stop = Stop {
            catch: &|| {},
            code: &|| code(&clock),
        };
        let (r, _) = run_flow_stop(
            &cfg,
            true,
            &mut input,
            &agent,
            &FakeOpener::default(),
            &clock,
            &stop,
        );
        assert_eq!(r.is_err(), stop_at.is_some(), "{name}: {r:?}");
        let other = agent.other.borrow().clone().unwrap();
        assert_eq!(
            on_disk(&cfg),
            other,
            "{name}: the other request was touched"
        );
    }
}

#[test]
fn a_stop_takes_the_request_back_and_ends_the_flow() {
    for code in [130, 143, 129] {
        let (_root, cfg) = setup(&format!("flow-stop-{code}"), &["~"]);
        let agent = ScriptedAgent::new(&cfg.dir, u64::MAX, None);
        let clock = Clock::at(1000);
        let mut input = Cursor::new(FOLDERS_ONLY);
        let stop = Stop {
            catch: &|| {},
            code: &|| (clock.mono() >= Duration::from_secs(1004)).then_some(code),
        };
        let (r, _) = run_flow_stop(
            &cfg,
            true,
            &mut input,
            &agent,
            &FakeOpener::default(),
            &clock,
            &stop,
        );
        assert_eq!(r.unwrap_err(), "interrupted");
        assert_eq!(clock.mono(), Duration::from_secs(1004));
        no_request(&cfg);
    }
}

#[test]
fn a_stop_ends_the_settings_walk_too() {
    let (_root, cfg) = setup("flow-stop-walk", &[]);
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::NotAllowed)));
    let opener = FakeOpener::default();
    let clock = Clock::at(1000);
    // Only Full Disk Access: straight to the walk, no request.
    let mut input = Cursor::new("n\nn\nn\ny\n");
    let stop = Stop {
        catch: &|| {},
        code: &|| (clock.mono() >= Duration::from_secs(1006)).then_some(130),
    };
    let (r, _) = run_flow_stop(&cfg, true, &mut input, &agent, &opener, &clock, &stop);
    assert_eq!(r.unwrap_err(), "interrupted");
    assert!(clock.mono() < Duration::from_secs(1000 + WALK_ITEM_SECS));
    assert_eq!(opener.urls.borrow().len(), 1);
}

#[test]
fn stop_signals_are_only_caught_after_the_questions() {
    use std::cell::Cell;
    let catches = Cell::new(0);
    let stop = Stop {
        catch: &|| catches.set(catches.get() + 1),
        code: &|| None,
    };
    let clock = Clock::at(1000);
    // Nothing to set up: the questions are never reached.
    let (_root, cfg) = setup("flow-catch-none", &["~"]);
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::Allowed)));
    let (r, out) = run_flow_stop(
        &cfg,
        true,
        &mut NoInput,
        &agent,
        &FakeOpener::default(),
        &clock,
        &stop,
    );
    r.unwrap();
    assert!(out.ends_with("Nothing left to set up.\n"), "{out}");
    assert_eq!(catches.get(), 0);
    // Not on a terminal: no questions either.
    let (r, _) = run_flow_stop(
        &cfg,
        false,
        &mut NoInput,
        &agent,
        &FakeOpener::default(),
        &clock,
        &stop,
    );
    r.unwrap();
    assert_eq!(catches.get(), 0);
    // After the questions are answered, once.
    let (_root, cfg) = setup("flow-catch-once", &["~"]);
    let agent =
        FakeAgent::new(|now| Some(report_with(now, |_| State::NotAsked))).answering(&cfg.dir, 1);
    let mut input = Cursor::new(FOLDERS_ONLY);
    let (r, _) = run_flow_stop(
        &cfg,
        true,
        &mut input,
        &agent,
        &FakeOpener::default(),
        &clock,
        &stop,
    );
    r.unwrap();
    assert_eq!(catches.get(), 1);
}

// ---- the setup window: where it opens ----

const SETUP_NAME: &str = "Vitruvian Desktop Relay Setup.app";
const OWN_EXE: &str = "/Apps/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay";
const OWN_SETUP: &str =
    "/Apps/Vitruvian Desktop Relay.app/Contents/Helpers/Vitruvian Desktop Relay Setup.app";
const HOME: &str = "/Users/x";
const INSTALLED_SETUP: &str = "/Users/x/.local/share/vrelay/Vitruvian Desktop Relay.app/Contents/Helpers/Vitruvian Desktop Relay Setup.app";

/// Records the apps it was asked to open; `ok` is whether it says it did.
struct FakeLauncher {
    ok: bool,
    opened: RefCell<Vec<PathBuf>>,
}

impl FakeLauncher {
    fn new(ok: bool) -> Self {
        FakeLauncher {
            ok,
            opened: RefCell::new(Vec::new()),
        }
    }
}

impl AppLauncher for FakeLauncher {
    fn open_app(&self, app: &Path) -> bool {
        self.opened.borrow_mut().push(app.to_path_buf());
        self.ok
    }
}

/// What a test's `SetupWindow` stands on: an environment, the files that
/// exist, and this program's path.
struct Scene {
    env: Vec<(&'static str, &'static str)>,
    files: Vec<&'static str>,
    exe: Option<&'static str>,
    launcher: FakeLauncher,
}

impl Scene {
    fn new(files: &[&'static str]) -> Self {
        Scene {
            env: Vec::new(),
            files: files.to_vec(),
            exe: Some(OWN_EXE),
            launcher: FakeLauncher::new(true),
        }
    }
    fn with_env(mut self, k: &'static str, v: &'static str) -> Self {
        self.env.push((k, v));
        self
    }
    fn window<T>(&self, f: impl FnOnce(&SetupWindow) -> T) -> T {
        let env = |k: &str| {
            self.env
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        };
        let exists = |p: &Path| self.files.iter().any(|f| Path::new(f) == p);
        f(&SetupWindow {
            env: &env,
            exe: self.exe.map(PathBuf::from),
            home: Path::new(HOME),
            exists: &exists,
            launcher: &self.launcher,
        })
    }
    fn permissions(&self, terminal: bool) -> (bool, String) {
        let (opened, out, _) = self.permissions_err(terminal);
        (opened, out)
    }
    /// Also what went to stderr.
    fn permissions_err(&self, terminal: bool) -> (bool, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let opened = self.window(|w| w.open_for_permissions(terminal, &mut out, &mut err));
        (
            opened,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }
    /// The no-arguments decision, and what it said on stderr.
    fn as_app(&self, terminals: [bool; 3]) -> (bool, String) {
        let mut err = Vec::new();
        let opened = self.window(|w| w.open_when_launched_as_app(terminals, &mut err));
        (opened, String::from_utf8(err).unwrap())
    }
    fn opened(&self) -> Vec<String> {
        self.launcher
            .opened
            .borrow()
            .iter()
            .map(|p| p.display().to_string())
            .collect()
    }
}

#[test]
fn the_setup_app_is_next_to_this_program_or_in_the_installed_app() {
    let home = Path::new(HOME);
    let own = Path::new(OWN_EXE);
    let has =
        |files: &'static [&'static str]| move |p: &Path| files.iter().any(|f| Path::new(f) == p);
    assert_eq!(
        setup_app_path(Some(own), home, &has(&[OWN_SETUP])),
        Some(PathBuf::from(OWN_SETUP))
    );
    // Both exist: this program's own app wins.
    assert_eq!(
        setup_app_path(Some(own), home, &has(&[OWN_SETUP, INSTALLED_SETUP])),
        Some(PathBuf::from(OWN_SETUP))
    );
    // Not beside it (a release without the app, or a copy run from elsewhere):
    // the installed one.
    assert_eq!(
        setup_app_path(Some(own), home, &has(&[INSTALLED_SETUP])),
        Some(PathBuf::from(INSTALLED_SETUP))
    );
    // Not where it lives: only the installed one is looked for.
    let elsewhere = Path::new("/tmp/build/vrelay");
    assert_eq!(
        setup_app_path(Some(elsewhere), home, &has(&[INSTALLED_SETUP])),
        Some(PathBuf::from(INSTALLED_SETUP))
    );
    assert_eq!(setup_app_path(Some(elsewhere), home, &has(&[])), None);
    assert_eq!(
        setup_app_path(
            Some(elsewhere),
            home,
            &has(&["/tmp/Contents/Helpers/Vitruvian Desktop Relay Setup.app"])
        ),
        None
    );
    // No path to itself.
    assert_eq!(
        setup_app_path(None, home, &has(&[INSTALLED_SETUP])),
        Some(PathBuf::from(INSTALLED_SETUP))
    );
    assert_eq!(setup_app_path(None, home, &has(&[])), None);
    assert!(SETUP_NAME == SETUP_APP_NAME && OWN_SETUP.ends_with(SETUP_NAME));
}

#[test]
fn the_setup_app_is_found_through_the_link_from_the_state_folder() {
    // A real symlink, as the installer makes (`~/.local/share/vrelay/vrelay`
    // pointing into the app), resolved the way `main` resolves it.
    let root = test_dir("setup-link");
    let app = root.join("Vitruvian Desktop Relay.app/Contents");
    std::fs::create_dir_all(app.join("MacOS")).unwrap();
    std::fs::create_dir_all(app.join("Helpers").join(SETUP_NAME)).unwrap();
    std::fs::write(app.join("MacOS/vrelay"), b"").unwrap();
    let share = root.join("share");
    std::fs::create_dir_all(&share).unwrap();
    std::os::unix::fs::symlink(app.join("MacOS/vrelay"), share.join("vrelay")).unwrap();
    let resolved = std::fs::canonicalize(share.join("vrelay")).unwrap();
    let found = setup_app_path(Some(&resolved), &root.join("home"), &|p| p.exists());
    assert_eq!(
        found.map(|p| std::fs::canonicalize(p).unwrap()),
        Some(std::fs::canonicalize(app.join("Helpers").join(SETUP_NAME)).unwrap())
    );
}

#[test]
fn a_screen_session_has_neither_ssh_variable() {
    let with = |vars: &'static [(&'static str, &'static str)]| {
        screen_session(&|k| {
            vars.iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        })
    };
    assert!(with(&[]));
    assert!(!with(&[("SSH_CONNECTION", "1.2.3.4 5 6.7.8.9 22")]));
    assert!(!with(&[("SSH_TTY", "/dev/ttys003")]));
    assert!(!with(&[("SSH_CLIENT", "1.2.3.4 5 22")]));
    assert!(!with(&[
        ("SSH_CONNECTION", "a b c d"),
        ("SSH_TTY", "/dev/ttys003")
    ]));
    // Set but empty is not a session.
    assert!(with(&[
        ("SSH_CONNECTION", ""),
        ("SSH_CLIENT", ""),
        ("SSH_TTY", "")
    ]));
    // Other variables do not matter.
    assert!(with(&[("TERM", "xterm"), ("SSH_AUTH_SOCK", "/tmp/agent")]));
}

#[test]
fn permissions_opens_the_setup_window_on_a_screen_session() {
    let scene = Scene::new(&[OWN_SETUP]);
    let (opened, out) = scene.permissions(false);
    assert!(opened);
    assert_eq!(
        out,
        "Opened the setup window. To do it here instead: vrelay permissions --terminal\n"
    );
    assert_eq!(scene.opened(), vec![OWN_SETUP.to_string()]);
    // The installed app, when it is not beside this program.
    let scene = Scene::new(&[INSTALLED_SETUP]);
    assert!(scene.permissions(false).0);
    assert_eq!(scene.opened(), vec![INSTALLED_SETUP.to_string()]);
}

#[test]
fn permissions_runs_the_terminal_flow_when_it_should() {
    // --terminal.
    let scene = Scene::new(&[OWN_SETUP]);
    assert_eq!(scene.permissions(true), (false, String::new()));
    assert!(scene.opened().is_empty());
    // Over SSH, either variable.
    for var in ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"] {
        let scene = Scene::new(&[OWN_SETUP]).with_env(var, "x");
        assert_eq!(scene.permissions(false), (false, String::new()), "{var}");
        assert!(scene.opened().is_empty(), "{var}");
    }
    // No setup app (a release without it): no error, nothing printed, no open.
    let scene = Scene::new(&[]);
    assert_eq!(scene.permissions(false), (false, String::new()));
    assert!(scene.opened().is_empty());
    // `open` fails: it was tried once, nothing is printed, the flow runs.
    let mut scene = Scene::new(&[OWN_SETUP]);
    scene.launcher = FakeLauncher::new(false);
    assert_eq!(scene.permissions(false), (false, String::new()));
    assert_eq!(scene.opened(), vec![OWN_SETUP.to_string()]);
    let (_, _, err) = scene.permissions_err(false);
    assert_eq!(
        err,
        "Couldn't open the setup window; asking in the terminal instead.\n"
    );
    // Nothing on stderr when it simply is not offered, or when it worked.
    assert_eq!(Scene::new(&[]).permissions_err(false).2, "");
    assert_eq!(Scene::new(&[OWN_SETUP]).permissions_err(true).2, "");
    assert_eq!(Scene::new(&[OWN_SETUP]).permissions_err(false).2, "");
}

#[test]
fn started_with_no_arguments_and_no_terminal_it_opens_the_setup_window() {
    let scene = Scene::new(&[OWN_SETUP]);
    assert_eq!(scene.as_app([false, false, false]), (true, String::new()));
    assert_eq!(scene.opened(), vec![OWN_SETUP.to_string()]);
    // An empty SSH variable is not a session.
    let scene = Scene::new(&[OWN_SETUP])
        .with_env("SSH_CONNECTION", "")
        .with_env("SSH_TTY", "");
    assert!(scene.as_app([false, false, false]).0);
}

#[test]
fn started_with_no_arguments_over_ssh_it_prints_usage_instead() {
    // `ssh mac vrelay` with no tty, a cron job or a script: not the screen.
    for var in ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"] {
        let scene = Scene::new(&[OWN_SETUP]).with_env(var, "x");
        assert_eq!(
            scene.as_app([false, false, false]),
            (false, String::new()),
            "{var}"
        );
        assert!(scene.opened().is_empty(), "{var}");
    }
}

#[test]
fn started_with_no_arguments_on_any_terminal_it_prints_usage_instead() {
    for terminals in [
        [true, false, false],
        [false, true, false],
        [false, false, true],
        [true, true, true],
    ] {
        let scene = Scene::new(&[OWN_SETUP]);
        assert!(!scene.as_app(terminals).0, "{terminals:?}");
        assert!(scene.opened().is_empty(), "{terminals:?}");
    }
}

#[test]
fn started_with_no_arguments_without_the_app_or_with_open_failing_it_prints_usage() {
    let scene = Scene::new(&[]);
    assert_eq!(scene.as_app([false, false, false]), (false, String::new()));
    assert!(scene.opened().is_empty());
    let mut scene = Scene::new(&[OWN_SETUP]);
    scene.launcher = FakeLauncher::new(false);
    assert_eq!(
        scene.as_app([false, false, false]),
        (false, "Couldn't open the setup window.\n".to_string())
    );
    assert_eq!(scene.opened(), vec![OWN_SETUP.to_string()]);
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[test]
fn each_mode_is_read_from_its_arguments() {
    assert_eq!(parse_mode(&[]), Ok(Mode::Window));
    assert_eq!(parse_mode(&args(&["--terminal"])), Ok(Mode::Terminal));
    assert_eq!(parse_mode(&args(&["--probe"])), Ok(Mode::Probe));
    assert_eq!(parse_mode(&args(&["--report"])), Ok(Mode::Report));
    assert_eq!(
        parse_mode(&args(&["--ask", "desktop_folder"])),
        Ok(Mode::Ask("desktop_folder".into()))
    );
}

#[test]
fn an_extra_or_missing_argument_is_a_usage_error_with_exit_64() {
    assert_eq!(EXIT_USAGE, 64);
    for bad in [
        &["--report", "x"][..],
        &["--terminal", "x"],
        &["--probe", "x"],
        &["--ask"],
        &["--ask", "desktop_folder", "x"],
    ] {
        let f = parse_mode(&args(bad)).unwrap_err();
        assert_eq!(f.code, EXIT_USAGE, "{bad:?}");
        assert!(
            f.message.starts_with("usage: vrelay permissions"),
            "{bad:?}: {}",
            f.message
        );
    }
    // An argument it doesn't know is the usual usage mistake, exit 1.
    let f = parse_mode(&args(&["--bogus"])).unwrap_err();
    assert_eq!(
        (f.code, f.message.as_str()),
        (1, "usage: vrelay permissions [--terminal]")
    );
}

/// A writer whose reader has gone: every write fails, as with a closed pipe.
struct GonePipe;

impl std::io::Write for GonePipe {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }
}

#[test]
fn the_report_goes_out_as_one_line_and_a_gone_reader_is_no_panic() {
    let agent = FakeAgent::new(|now| Some(report_with(now, |_| State::Allowed)));
    let mut out = Vec::new();
    print_report(&agent, &|| 5000, &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert_eq!(text.matches('\n').count(), 1, "{text}");
    assert_eq!(text.trim_end(), report_json(&agent, &|| 5000).unwrap());
    // The setup window gave up and closed the pipe: no panic (exit 101).
    assert_eq!(print_report(&agent, &|| 5000, &mut GonePipe), Ok(()));
    // The agent not running still fails as before.
    let mut stopped = FakeAgent::new(|_| None);
    stopped.running = false;
    assert_eq!(
        print_report(&stopped, &|| 5000, &mut Vec::new())
            .unwrap_err()
            .code,
        EXIT_NOT_RUNNING
    );
}

#[test]
fn creating_a_request_clears_temporary_files_a_killed_command_left() {
    let (_root, cfg) = setup("stale-tmp", &["~"]);
    let dir = &cfg.dir;
    let old = dir.join(format!(".{REQUEST_FILE}.111.0.5.tmp"));
    let recent = dir.join(format!(".{REQUEST_FILE}.222.0.6.tmp"));
    let unrelated = dir.join("other.tmp");
    for p in [&old, &recent, &unrelated] {
        std::fs::write(p, b"{}").unwrap();
    }
    let long_ago = std::time::SystemTime::now() - Duration::from_secs(STALE_TEMPORARY_SECS + 30);
    for p in [&old, &unrelated] {
        std::fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
    }
    create_request(dir, &[Service::Desktop], 5000).unwrap();
    assert!(!old.exists(), "a leftover over a minute old is removed");
    assert!(recent.exists(), "one being written now is left alone");
    assert!(unrelated.exists(), "only the request's own temporary files");
    assert_eq!(STALE_TEMPORARY_SECS, 60);
}

/// An agent whose reports are read only when it is nudged, or once a minute
/// (as `vrelay run` reads them). A read takes a waiting request off the disk,
/// as the real one does ([`take_request`]), and `then` is what becomes of it.
struct ReadsWhenNudged {
    dir: PathBuf,
    then: Then,
    has: RefCell<Option<Request>>,
    report: RefCell<Report>,
    nudged_at: RefCell<Vec<u64>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Then {
    /// Its asking thread does not start (or it knows none of the items).
    Drops,
    /// It asks, and restarts at this time: the new one knows nothing of it.
    RestartsAt(u64),
}

impl ReadsWhenNudged {
    fn new(dir: &Path, then: Then) -> ReadsWhenNudged {
        ReadsWhenNudged {
            dir: dir.to_path_buf(),
            then,
            has: RefCell::new(None),
            report: RefCell::new(report_with(4990, |_| State::NotAsked)),
            nudged_at: RefCell::new(Vec::new()),
        }
    }
    fn read(&self, now: u64) {
        if let Some(req) = take_request(&self.dir, now) {
            if self.then != Then::Drops {
                *self.has.borrow_mut() = Some(req);
            }
        }
        let mut r = report_with(now, |_| State::NotAsked);
        r.asking = self.has.borrow().as_ref().map(|q| privacy::AskingNow {
            id: Some(q.id.clone()),
            items: q.items.clone(),
            since: now,
        });
        *self.report.borrow_mut() = r;
    }
}

impl AgentStatus for ReadsWhenNudged {
    fn running(&self, _now: u64) -> bool {
        true
    }
    fn nudge(&self, now: u64) -> bool {
        self.nudged_at.borrow_mut().push(now);
        self.read(now);
        true
    }
    fn permissions(&self, now: u64) -> Option<Report> {
        let restarted = matches!(self.then, Then::RestartsAt(t) if now >= t);
        if restarted && self.has.borrow_mut().take().is_some() {
            // A new agent reads at once.
            self.read(now);
        }
        let last = self.report.borrow().checked_at;
        if now >= last + 60 {
            self.read(now);
        }
        Some(self.report.borrow().clone())
    }
}

/// Issue #6408: this used to wait 600 seconds, with every ask button in the
/// setup window off until then.
#[test]
fn ask_stops_within_seconds_when_the_agent_loses_the_request() {
    // Taken at once and dropped. The report at hand may be from before that, so
    // one more is asked for, and it settles it.
    let (_root, cfg) = setup("ask-dropped", &["~"]);
    let agent = ReadsWhenNudged::new(&cfg.dir, Then::Drops);
    let clock = Clock::at(5000);
    let f = ask_with(&cfg, &agent, "desktop_folder", &clock).unwrap_err();
    assert_eq!((f.code, f.message.as_str()), (3, LOST));
    assert_eq!(clock.mono(), Duration::from_secs(5002));
    assert_eq!(*agent.nudged_at.borrow(), vec![5000, 5001]);

    // The agent restarts with the dialog up, long after the 120 seconds.
    let (_root, cfg) = setup("ask-restart", &["~"]);
    let agent = ReadsWhenNudged::new(&cfg.dir, Then::RestartsAt(5200));
    let clock = Clock::at(5000);
    let f = ask_with(&cfg, &agent, "desktop_folder", &clock).unwrap_err();
    assert_eq!((f.code, f.message.as_str()), (3, LOST));
    assert_eq!(clock.mono(), Duration::from_secs(5200));
    // A dialog that was up needed no more nudges than the first.
    assert_eq!(*agent.nudged_at.borrow(), vec![5000]);

    // The same, for an agent whose every report is new.
    let (_root, cfg) = setup("ask-loses", &["~"]);
    let mut agent = ScriptedAgent::new(&cfg.dir, 5010, None);
    agent.loses_at = Some(5150);
    let clock = Clock::at(5000);
    let f = ask_with(&cfg, &agent, "automation", &clock).unwrap_err();
    assert_eq!(f.code, EXIT_LOST);
    assert_eq!(clock.mono(), Duration::from_secs(5150));
}

#[test]
fn the_terminal_flow_stops_waiting_for_a_lost_request() {
    let (_root, cfg) = setup("flow-lost", &["~"]);
    let agent = ReadsWhenNudged::new(&cfg.dir, Then::Drops);
    let clock = Clock::at(5000);
    let mut input = Cursor::new(FOLDERS_ONLY);
    let (r, out) = run_flow(
        &cfg,
        true,
        &mut input,
        &agent,
        &FakeOpener::default(),
        &clock,
    );
    r.unwrap();
    assert!(
        out.ends_with(
            "vrelay restarted or couldn't ask, so macOS won't show these questions. \
             Run vrelay permissions again.\n"
        ),
        "{out}"
    );
    assert!(!out.contains(TIMEOUT), "{out}");
    assert_eq!(clock.mono(), Duration::from_secs(5002));
}

/// Counts its nudges, for [`LostWatch`] alone.
#[derive(Default)]
struct Nudged(Cell<u32>);

impl AgentStatus for Nudged {
    fn running(&self, _now: u64) -> bool {
        true
    }
    fn nudge(&self, _now: u64) -> bool {
        self.0.set(self.0.get() + 1);
        true
    }
    fn permissions(&self, _now: u64) -> Option<Report> {
        unreachable!("it is handed the report")
    }
}

impl Nudged {
    /// One look of `w` at `at` seconds, with the file gone and a report begun
    /// at `began` seconds.
    fn look(&self, w: &mut LostWatch, at: u64, began: Option<u64>, known: bool) -> bool {
        // Its time of day says nothing: the Mac's clock was set back.
        let mut r = report_with(7, |_| State::NotAsked);
        r.began = began.map(Duration::from_secs);
        w.lost(self, Some(&r), false, known, 5000, Duration::from_secs(at))
    }
}

#[test]
fn a_request_is_lost_only_by_a_report_begun_after_it_went() {
    let agent = Nudged::default();
    // However many reports from before that land late, they say nothing.
    let mut w = LostWatch::default();
    for (at, began) in [(1000, 990), (1001, 997), (1002, 998), (1003, 999)] {
        assert!(!agent.look(&mut w, at, Some(began), false), "{began}");
    }
    assert!(!w.lost(&agent, None, false, false, 5000, Duration::from_secs(1004)));
    // The first one from after settles it.
    assert!(agent.look(&mut w, 1005, Some(1000), false));

    // Named, for as long as the dialog is up; then the agent restarts.
    let mut w = LostWatch::default();
    for (at, began) in [(1000, 1000), (1060, 1059), (1120, 1119)] {
        assert!(!agent.look(&mut w, at, Some(began), true));
    }
    assert!(agent.look(&mut w, 1121, Some(1121), false));

    // The file is there after all (one read of it failed): it starts over.
    let mut w = LostWatch::default();
    assert!(!agent.look(&mut w, 1000, Some(999), false));
    let r = report_with(1005, |_| State::NotAsked);
    assert!(!w.lost(
        &agent,
        Some(&r),
        true,
        false,
        5000,
        Duration::from_secs(1005)
    ));
    assert!(!agent.look(&mut w, 1010, Some(1005), false));
    assert!(agent.look(&mut w, 1011, Some(1010), false));

    // An older agent doesn't say.
    let mut w = LostWatch::default();
    for at in 1000..1100 {
        assert!(!agent.look(&mut w, at, None, false));
    }
}

/// What [`LostWatch`] relies on: a request taken by the time a report says it
/// began is in that report. Here one is taken while that time is read.
#[test]
fn a_report_names_every_request_taken_before_it_began() {
    let (_root, cfg) = setup("began", &["~"]);
    let asking = Arc::new(Asking::default());
    let (asker, _release) = BlockingAsker::new();
    let id = RefCell::new(String::new());
    let r = ask_and_read(
        &asking,
        &cfg.dir,
        &cfg.home,
        asker.clone(),
        &PlainProbe,
        &|| 5000,
        &|| {
            *id.borrow_mut() = write_request(&cfg.dir, &[Service::Desktop], 5000).unwrap();
            let log: crate::bridge::Log = Arc::new(|_| {});
            let done: crate::link::ReadAgain = Arc::new(|| {});
            assert!(asking.start(&cfg.dir, &cfg.home, asker.clone(), 5000, log, done));
            Duration::from_secs(77)
        },
        Arc::new(|_| {}),
        &(Arc::new(|| {}) as crate::link::ReadAgain),
    );
    assert_eq!(r.began, Some(Duration::from_secs(77)));
    let named = r.asking.and_then(|a| a.id).or(r.handled);
    assert_eq!(named, Some(id.into_inner()));
}

#[test]
fn the_agent_is_asked_for_a_report_until_one_settles_it() {
    // At once, then every ten seconds if none comes: a nudge can be missed.
    let agent = Nudged::default();
    let mut w = LostWatch::default();
    let mut nudged = Vec::new();
    for look in 0..21 {
        let before = agent.0.get();
        assert!(!agent.look(&mut w, 1000 + look, Some(999), false));
        if agent.0.get() > before {
            nudged.push(look);
        }
    }
    assert_eq!(nudged, vec![0, 10, 20]);
    // Never while the dialog is up.
    let agent = Nudged::default();
    let mut w = LostWatch::default();
    for t in 1000..1100 {
        assert!(!agent.look(&mut w, t, Some(t), true));
    }
    assert_eq!(agent.0.get(), 0);
}

#[test]
fn the_dialog_on_screen_is_matched_by_request_id() {
    let items = [Service::Desktop, Service::Documents];
    let asking = |id: Option<&str>, service, since| privacy::AskingNow {
        id: id.map(str::to_string),
        items: vec![service],
        since,
    };
    // Named: only the id counts (the agent notes the time before it takes the
    // file, so `since` can be a second early).
    assert!(is_asking(
        &asking(Some("aa"), Service::Desktop, 900),
        "aa",
        &items,
        1000
    ));
    assert!(!is_asking(
        &asking(Some("bb"), Service::Desktop, 1000),
        "aa",
        &items,
        1000
    ));
    // Not named (an older agent): one of our items, not begun well before us.
    for (service, since, ours) in [
        (Service::Documents, 1000, true),
        (Service::Documents, 995, true),
        (Service::Documents, 994, false),
        (Service::AppleScript, 1000, false),
        (Service::Desktop, u64::MAX, true),
    ] {
        assert_eq!(
            is_asking(&asking(None, service, since), "aa", &items, 1000),
            ours,
            "{service:?} {since}"
        );
    }
}

/// Runs `remove` while another command, which has looked at the request file
/// and is about to replace it, holds the lock; that command then puts `new` in
/// its place and lets go. `remove` must act on `new`, not on what was there
/// when it started: `old`, written first, whose id it is given. Returns its
/// result and the id of `new`.
fn swap_under_the_lock<T: Send + 'static>(
    dir: &Path,
    now: u64,
    old: impl Fn() -> String,
    remove: impl Fn(&Path, &str) -> T + Send + Sync + 'static,
) -> (T, String) {
    let remove = Arc::new(remove);
    for _ in 0..20 {
        let _ = std::fs::remove_file(dir.join(REQUEST_FILE));
        let old = old();
        let started = std::time::Instant::now();
        let lock = lock_removal(dir).expect("the lock");
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = {
            let (dir, remove) = (dir.to_path_buf(), remove.clone());
            std::thread::spawn(move || {
                tx.send(()).unwrap();
                remove(&dir, &old)
            })
        };
        rx.recv().unwrap();
        // Long enough for it to get as far as the lock. If it is slower, it
        // meets `new` (put there in one step), which passes too.
        std::thread::sleep(Duration::from_millis(100));
        let new = write_request(dir, &[Service::Documents], now).unwrap();
        let held = started.elapsed();
        drop(lock);
        let result = thread.join().unwrap();
        // Held for so long (a stalled machine) that `remove` may have gone
        // ahead without the lock, as it should: that says nothing.
        if held < REMOVAL_LOCK_WAIT {
            return (result, new);
        }
    }
    panic!("the lock was held for too long every time");
}

fn id_on_disk(dir: &Path) -> Option<String> {
    let v: Value = serde_json::from_slice(&std::fs::read(dir.join(REQUEST_FILE)).ok()?).ok()?;
    v["id"].as_str().map(str::to_string)
}

/// Issue #6408: two commands met one stale request; the slower one removed the
/// request the faster one had just written.
#[test]
fn clearing_a_stale_request_never_removes_a_new_one() {
    let (_root, cfg) = setup("swap-create", &["~"]);
    let dir = cfg.dir.clone();
    let stale = move || write_request(&dir, &[Service::Desktop], 1000).unwrap();
    let (made, new) = swap_under_the_lock(&cfg.dir, 5000, &stale, |dir, _| {
        create_request(dir, &[Service::Downloads], 5000)
    });
    assert_eq!(made, Err(CreateError::Busy));
    assert_eq!(id_on_disk(&cfg.dir), Some(new));

    // Many at once on one stale file: one wins and its request stays.
    for round in 0..20 {
        stale();
        let barrier = Arc::new(std::sync::Barrier::new(4));
        let made: Vec<_> = (0..4)
            .map(|_| {
                let (dir, barrier) = (cfg.dir.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    create_request(&dir, &[Service::Downloads], 5000)
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect();
        let won: Vec<_> = made.iter().flatten().cloned().collect();
        assert_eq!(won.len(), 1, "round {round}: {made:?}");
        assert_eq!(id_on_disk(&cfg.dir).as_ref(), won.first(), "round {round}");
    }
}

/// The same when another command has cleared the stale file already: a request
/// written between this one's look and its removal has to stay.
#[test]
fn clearing_nothing_never_removes_a_request_written_meanwhile() {
    let (_root, cfg) = setup("swap-nothing", &["~"]);
    let new = write_request(&cfg.dir, &[Service::Documents], 5000).unwrap();
    assert_eq!(clear_found(&cfg.dir, Found::Nothing), Ok(()));
    assert_eq!(id_on_disk(&cfg.dir).as_ref(), Some(&new));
    assert_eq!(
        clear_found(&cfg.dir, Found::Waiting),
        Err(CreateError::Busy)
    );
    assert_eq!(id_on_disk(&cfg.dir), Some(new));
    assert_eq!(clear_found(&cfg.dir, Found::Dead), Ok(()));
    assert_eq!(id_on_disk(&cfg.dir), None);
}

#[test]
fn withdrawing_never_removes_another_commands_request() {
    let (_root, cfg) = setup("swap-withdraw", &["~"]);
    let mine = || write_request(&cfg.dir, &[Service::Desktop], 5000).unwrap();
    let (withdrawn, new) = swap_under_the_lock(&cfg.dir, 5001, mine, withdraw_request);
    assert!(!withdrawn);
    assert_eq!(id_on_disk(&cfg.dir), Some(new));
}

#[test]
fn the_agent_never_drops_a_new_request_with_a_stale_one() {
    let (_root, cfg) = setup("swap-take", &["~"]);
    let stale = || write_request(&cfg.dir, &[Service::Desktop], 1000).unwrap();
    let (taken, new) = swap_under_the_lock(&cfg.dir, 5000, stale, |dir, _| take_request(dir, 5000));
    assert_eq!(taken.map(|r| r.id), Some(new));
    assert_eq!(id_on_disk(&cfg.dir), None);
}

#[test]
fn a_command_paused_with_the_lock_does_not_stop_the_agent() {
    let (_root, cfg) = setup("paused-lock", &["~"]);
    let id = write_request(&cfg.dir, &[Service::Desktop], 5000).unwrap();
    let _paused = lock_removal(&cfg.dir).expect("the lock");
    let started = std::time::Instant::now();
    assert_eq!(take_request(&cfg.dir, 5000).map(|r| r.id), Some(id));
    assert!(started.elapsed() >= REMOVAL_LOCK_WAIT);
    // With no request there is nothing to wait for.
    let started = std::time::Instant::now();
    assert_eq!(take_request(&cfg.dir, 5000), None);
    assert!(started.elapsed() < REMOVAL_LOCK_WAIT);
}

/// The setup window's half is `VrelayRequirementsTests.swift`: its rows ask
/// with the keys in this file. Each side once tested only its own names, the
/// window sent `desktop` where this takes `desktop_folder`, and every ask
/// button in it did nothing.
#[test]
fn every_key_the_setup_window_asks_with_is_one_ask_takes() {
    let (_root, cfg) = setup("window-keys", &["~"]);
    let keys =
        std::fs::read_to_string(crate::agents_tests::runfile("setup/ask-keys.list")).unwrap();
    assert_eq!(keys.lines().count(), 4, "{keys}");
    let mut agent = FakeAgent::new(|_| None);
    agent.running = false;
    for key in keys.lines() {
        let f = ask_with(&cfg, &agent, key, &Clock::at(5000)).unwrap_err();
        assert_eq!(f.code, EXIT_NOT_RUNNING, "{key}: {}", f.message);
    }
}
