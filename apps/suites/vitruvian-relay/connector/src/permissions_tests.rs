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
            let v: Value =
                serde_json::from_slice(&std::fs::read(dir.join(REQUEST_FILE)).unwrap()).unwrap();
            *self.pending.borrow_mut() = Some((v["id"].as_str().unwrap().to_string(), now));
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
fn full_disk_access_opens_settings_and_reveals() {
    let (_root, cfg) = setup("fda", &[]);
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
    // Nothing else was chosen: no request, no nudge.
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
    assert_eq!(agent.nudges.get(), 0);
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

fn turn_on(pane: &str) -> String {
    format!(
        "Switch on Vitruvian Desktop Relay under {pane} in System Settings. If it isn't listed, \
         click + and drag it in from the Finder window."
    )
}

/// Runs the flow with an agent that finishes asking after a second and then
/// reports `after` for each service (everything allowed except what `after`
/// says), the questions answered by `answers` (in the order: folders if
/// offered, AppleScript, Accessibility, Screen Recording, Full Disk Access).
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
fn accessibility_or_screen_recording_not_on_yet_opens_its_pane_and_says_what_to_do() {
    // Asked about, but switched on only in System Settings: still not
    // allowed when the asking is done (or never even listed).
    for (answers, chosen, url, pane) in [
        (
            "n\ny\nn\nn\n",
            "accessibility",
            ACCESSIBILITY_URL,
            "Accessibility",
        ),
        (
            "n\nn\ny\nn\n",
            "screen_recording",
            SCREEN_URL,
            "Screen & System Audio Recording",
        ),
    ] {
        for stuck in [State::NotAllowed, State::NotAsked, State::Unknown] {
            let (cfg, opener, out) = flow_after("turn-on", answers, move |s| match s {
                Service::Accessibility | Service::ScreenRecording => stuck,
                _ => State::Allowed,
            });
            assert_eq!(request_items(&cfg.dir), vec![chosen]);
            assert!(
                out.ends_with(&format!("{}\n", turn_on(pane))),
                "{chosen} {stuck:?}: {out}"
            );
            assert!(!out.contains(TIMEOUT), "{out}");
            assert_eq!(*opener.urls.borrow(), vec![url.to_string()], "{chosen}");
            assert_eq!(
                *opener.revealed.borrow(),
                vec![app_path(&cfg.home)],
                "{chosen}"
            );
        }
    }
}

#[test]
fn both_not_on_yet_open_the_first_pane_only_and_name_the_other() {
    let (cfg, opener, out) = flow_after("turn-on-both", "n\ny\ny\nn\n", |s| match s {
        Service::Accessibility | Service::ScreenRecording => State::NotAllowed,
        _ => State::Allowed,
    });
    // Only one pane can be showing: the one the line talks about.
    assert_eq!(*opener.urls.borrow(), vec![ACCESSIBILITY_URL.to_string()]);
    assert_eq!(*opener.revealed.borrow(), vec![app_path(&cfg.home)]);
    let line = format!(
        "{} Then do the same under Screen & System Audio Recording (run vrelay permissions again to open it).\n",
        turn_on("Accessibility")
    );
    assert!(out.ends_with(&line), "{out}");
    // Only the one still off is opened.
    let (cfg, opener, out) = flow_after("turn-on-one-of-two", "n\ny\ny\nn\n", |s| match s {
        Service::ScreenRecording => State::NotAllowed,
        _ => State::Allowed,
    });
    assert_eq!(*opener.urls.borrow(), vec![SCREEN_URL.to_string()]);
    assert_eq!(*opener.revealed.borrow(), vec![app_path(&cfg.home)]);
    assert!(!out.contains("Accessibility in System Settings"), "{out}");
    assert!(!out.contains("Then do the same"), "{out}");
}

#[test]
fn the_app_is_shown_once_in_the_whole_run_even_with_full_disk_access() {
    // Full Disk Access is chosen (its pane and the app are shown at once),
    // then Accessibility and Screen Recording stay off.
    let (cfg, opener, out) = flow_after("reveal-once", "n\ny\ny\ny\n", |s| match s {
        Service::Accessibility | Service::ScreenRecording => State::NotAllowed,
        _ => State::Allowed,
    });
    assert_eq!(
        *opener.revealed.borrow(),
        vec![app_path(&cfg.home)],
        "{out}"
    );
    assert_eq!(
        *opener.urls.borrow(),
        vec![
            "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles".to_string(),
            ACCESSIBILITY_URL.to_string()
        ]
    );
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
