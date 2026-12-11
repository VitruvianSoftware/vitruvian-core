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
const FDA_DONE: &str = "Click + below the list in System Settings, then drag Vitruvian Relay \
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
            "/Users/me/.local/share/vrelay/Vitruvian Relay.app/Contents/MacOS/vrelay".into(),
        ),
        items: ALL.into_iter().map(|s| (s, f(s))).collect(),
    }
}

/// A running (or not) agent whose permission report comes from `report`.
struct FakeAgent {
    running: bool,
    report: Box<dyn Fn(u64) -> Option<Report>>,
    nudges: Cell<u32>,
    polls: Cell<u32>,
}

impl FakeAgent {
    fn new(report: impl Fn(u64) -> Option<Report> + 'static) -> FakeAgent {
        FakeAgent {
            running: true,
            report: Box::new(report),
            nudges: Cell::new(0),
            polls: Cell::new(0),
        }
    }
}

impl AgentStatus for FakeAgent {
    fn running(&self, _now: u64) -> bool {
        self.running
    }
    fn nudge(&self, _now: u64) -> bool {
        self.nudges.set(self.nudges.get() + 1);
        self.running
    }
    fn permissions(&self, now: u64) -> Option<Report> {
        self.polls.set(self.polls.get() + 1);
        (self.report)(now)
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
    write_request(
        dir,
        &[Service::Desktop, Service::AppleScript, Service::Desktop],
        1000,
    )
    .unwrap();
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
        Some(vec![Service::Desktop, Service::AppleScript])
    );
    assert!(!path.exists());
    assert_eq!(take_request(dir, 1100), None);
}

#[test]
fn request_expires() {
    let (_root, cfg) = setup("expires", &["~"]);
    write_request(&cfg.dir, &[Service::Documents], 1000).unwrap();
    assert_eq!(take_request(&cfg.dir, 1301), None);
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
    // At exactly 300 seconds it still counts.
    write_request(&cfg.dir, &[Service::Documents], 1000).unwrap();
    assert_eq!(take_request(&cfg.dir, 1300), Some(vec![Service::Documents]));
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
        r#"{"created_at": 1000, "items": ["desktop", "/etc/passwd", "camera", 7, "full_disk_access"]}"#,
    )
    .unwrap();
    let items = take_request(&cfg.dir, 1000).unwrap();
    assert_eq!(items, vec![Service::Desktop]);
    // Full Disk Access cannot be asked for: nothing happens for it.
    let asker = FakeAsker::default();
    privacy::act_on_request(&[Service::FullDiskAccess], Path::new("/h"), &asker);
    assert!(asker.calls.borrow().is_empty(), "{:?}", asker.calls);
    // A file that is not JSON is dropped too.
    std::fs::write(cfg.dir.join(REQUEST_FILE), "not json").unwrap();
    assert_eq!(take_request(&cfg.dir, 1000), None);
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
}

#[test]
fn the_agent_acts_on_the_request_then_reads() {
    let (_root, cfg) = setup("agent", &["~"]);
    write_request(&cfg.dir, &[Service::Downloads], 1000).unwrap();
    struct Seen<'a>(&'a FakeAsker);
    impl Probe for Seen<'_> {
        fn preflight(&self, _: &str) -> Option<i32> {
            // Read after the question was asked.
            assert_eq!(self.0.calls.borrow().len(), 1);
            Some(0)
        }
        fn applescript(&self) -> State {
            State::Allowed
        }
        fn responsible(&self) -> Option<String> {
            None
        }
    }
    let asker = FakeAsker::default();
    let logged = RefCell::new(Vec::new());
    let r = answer_then_read(&cfg.dir, &cfg.home, &asker, &Seen(&asker), &|| 1001, &|s| {
        logged.borrow_mut().push(s.to_string())
    });
    assert_eq!(r.checked_at, 1001);
    assert_eq!(
        *asker.calls.borrow(),
        vec![format!("list {}", cfg.home.join("Downloads").display())]
    );
    assert!(!cfg.dir.join(REQUEST_FILE).exists());
    assert_eq!(logged.borrow().len(), 1, "{:?}", logged.borrow());
    assert!(logged.borrow()[0].contains("downloads"), "{:?}", logged);
    // With no request, it only reads.
    let asker = FakeAsker::default();
    struct Plain;
    impl Probe for Plain {
        fn preflight(&self, _: &str) -> Option<i32> {
            Some(2)
        }
        fn applescript(&self) -> State {
            State::NotAsked
        }
        fn responsible(&self) -> Option<String> {
            None
        }
    }
    answer_then_read(&cfg.dir, &cfg.home, &asker, &Plain, &|| 1002, &|_| {});
    assert!(asker.calls.borrow().is_empty());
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
        out.starts_with("Permissions (checked as Vitruvian Relay):\n"),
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
    });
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
    });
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
        vec![cfg.home.join(".local/share/vrelay/Vitruvian Relay.app")]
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
    });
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
fn an_old_report_does_not_count_as_an_answer() {
    let (_root, cfg) = setup("old-report", &["~"]);
    // The report on file predates the request, and says "unknown" (not
    // "not asked") for AppleScript; only one read after the request may end
    // the wait.
    let agent = FakeAgent::new(|now| {
        Some(report_with(now.min(1005), |s| {
            if s == Service::AppleScript {
                State::Unknown
            } else {
                State::Allowed
            }
        }))
    });
    let opener = FakeOpener::default();
    let clock = Clock::at(1010);
    let mut input = Cursor::new("y\nn\nn\nn\n");
    let (r, out) = run_flow(&cfg, true, &mut input, &agent, &opener, &clock);
    r.unwrap();
    assert!(out.ends_with(&format!("{TIMEOUT}\n")), "{out}");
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
