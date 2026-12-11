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
const FDA_Q: &str = "Give remote calls Full Disk Access? This reaches everything, including \
                     Mail, Messages and other apps' data. Most people should say no.";
const FDA_DONE: &str =
    "Click + below the list in System Settings, then drag Vitruvian Desktop Relay \
                        from the Finder window into it.";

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
        responsible: Some(
            "/Users/me/.local/share/vrelay/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay"
                .into(),
        ),
        items: ALL.into_iter().map(|s| (s, f(s))).collect(),
        asking: None,
        handled: None,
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
        self.running
    }
    fn permissions(&self, now: u64) -> Option<Report> {
        self.polls.set(self.polls.get() + 1);
        let mut r = (self.report)(now)?;
        if let (Some((id, at)), Some(after)) = (&*self.pending.borrow(), self.answer_after) {
            if now >= at + after {
                r.handled = Some(id.clone());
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

/// A clock that only moves when the code sleeps.
struct Clock(Cell<u64>);

impl Clock {
    fn at(t: u64) -> Clock {
        Clock(Cell::new(t))
    }
    fn now(&self) -> u64 {
        self.0.get()
    }
    fn sleep(&self, d: Duration) {
        self.0.set(self.0.get() + d.as_secs().max(1));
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
    let mut out = Vec::new();
    let r = run_with(
        cfg,
        interactive,
        input,
        &mut out,
        opener,
        agent,
        &|| clock.now(),
        &|d| clock.sleep(d),
    );
    (r, String::from_utf8(out).unwrap())
}

fn request_items(dir: &Path) -> Vec<String> {
    let v: Value = serde_json::from_slice(&std::fs::read(dir.join(REQUEST_FILE)).unwrap()).unwrap();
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
    assert_eq!(asker.calls(), vec!["applescript"]);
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
    assert_eq!(asker.calls(), vec!["applescript"]);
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
    let err = run(
        &cfg,
        true,
        &mut NoInput,
        &mut out,
        &opener,
        &|| 1000,
        &|_| panic!("slept"),
    )
    .unwrap_err();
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
    // A report that never names it is never an answer.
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
            .push((self.clock.now(), url.to_string()));
    }
    fn reveal(&self, path: &Path) {
        self.revealed
            .borrow_mut()
            .push((self.clock.now(), path.to_path_buf()));
    }
}

/// The whole flow with an agent that finishes asking one second after the
/// nudge (the request is read at 1000, so the dialogs are done at 1001) and
/// whose reports say `state(now, service)`, or nothing when `gone(now)`.
/// `answers` go to the questions (AppleScript, Accessibility, Screen
/// Recording, Full Disk Access; no folders are offered).
struct Walked {
    cfg: Config,
    out: String,
    panes: Vec<String>,
    opened: Vec<u64>,
    revealed: Vec<u64>,
    ended: u64,
}

fn walk_flow(
    name: &str,
    answers: &str,
    gone: impl Fn(u64) -> bool + 'static,
    state: impl Fn(u64, Service) -> State + 'static,
) -> Walked {
    let (_root, cfg) = setup(name, &[]);
    let agent =
        FakeAgent::new(move |now| (!gone(now)).then(|| report_with(now, |s| state(now, s))))
            .answering(&cfg.dir, 1);
    let clock = Clock::at(1000);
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
        ended: clock.now(),
        out,
        cfg,
    }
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

/// Runs the flow with an agent that finishes asking after a second and then
/// reports `after` for each service (what it says from 1001 on; unknown
/// before), the questions answered by `answers`.
fn flow_after(
    name: &str,
    answers: &str,
    after: impl Fn(Service) -> State + 'static,
) -> (Config, FakeOpener, String) {
    let (_root, cfg) = setup(name, &[]);
    let agent = FakeAgent::new(move |now| {
        Some(report_with(now, |s| {
            if now > 1000 {
                after(s)
            } else {
                State::Unknown
            }
        }))
    })
    .answering(&cfg.dir, 1);
    let opener = FakeOpener::default();
    let clock = Clock::at(1000);
    let mut input = Cursor::new(answers.to_string());
    let (r, out) = run_flow(&cfg, true, &mut input, &agent, &opener, &clock);
    r.unwrap();
    (cfg, opener, out)
}

#[test]
fn nothing_opens_when_they_are_allowed_or_were_not_chosen() {
    // Allowed by then.
    let (_, opener, out) = flow_after("on-already", "n\ny\ny\nn\n", |_| State::Allowed);
    assert!(opener.urls.borrow().is_empty(), "{:?}", opener.urls);
    assert!(opener.revealed.borrow().is_empty());
    assert!(!out.contains("Switch on"), "{out}");
    // Only AppleScript chosen (answered, whatever the others read).
    let (_, opener, out) = flow_after("applescript-only", "y\nn\nn\nn\n", |s| match s {
        Service::AppleScript => State::Allowed,
        _ => State::NotAllowed,
    });
    assert!(opener.urls.borrow().is_empty(), "{:?}", opener.urls);
    assert!(opener.revealed.borrow().is_empty());
    assert!(!out.contains("Switch on"), "{out}");
}

#[test]
fn applescript_not_asked_after_asking_says_macos_showed_nothing() {
    let (_, opener, out) = flow_after("no-question", "y\nn\nn\nn\n", |s| match s {
        Service::AppleScript => State::NotAsked,
        _ => State::Allowed,
    });
    assert!(out.ends_with(&format!("{NO_QUESTION}\n")), "{out}");
    assert!(opener.urls.borrow().is_empty());
    // Answered either way: no such line.
    for answer in [State::Allowed, State::NotAllowed] {
        let (_, _, out) = flow_after("question-answered", "y\nn\nn\nn\n", move |s| match s {
            Service::AppleScript => answer,
            _ => State::Allowed,
        });
        assert!(!out.contains(NO_QUESTION), "{answer:?}: {out}");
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
    // Answered: no such line.
    for answer in [State::Allowed, State::NotAllowed] {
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

    let first = check(&again);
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
