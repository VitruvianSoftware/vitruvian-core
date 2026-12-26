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

//! `privacy.rs`: the seven things vrelay reports, read through a fake probe,
//! their JSON in `status.json`, and the text `vrelay status` prints.

use std::cell::RefCell;

use serde_json::json;

use crate::privacy::*;

/// Answers from a table, and remembers which TCC services it was asked about.
#[derive(Default)]
struct FakeProbe {
    codes: Vec<(&'static str, i32)>,
    applescript: Option<State>,
    applescript_code: Option<i32>,
    responsible: Option<String>,
    asked: RefCell<Vec<String>>,
}

impl Probe for FakeProbe {
    fn preflight(&self, tcc_service: &str) -> Option<i32> {
        self.asked.borrow_mut().push(tcc_service.to_string());
        self.codes
            .iter()
            .find(|(s, _)| *s == tcc_service)
            .map(|(_, c)| *c)
    }
    fn applescript(&self) -> State {
        self.applescript.unwrap_or(State::Unknown)
    }
    fn applescript_code(&self) -> Option<i32> {
        self.applescript_code
    }
    fn responsible(&self) -> Option<String> {
        self.responsible.clone()
    }
}

const APP: &str = "/Users/me/.local/share/vrelay/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay";

fn fixed() -> Report {
    Report {
        checked_at: 1_765_400_000,
        began: Some(std::time::Duration::from_nanos(12_345_678_901_234_567)),
        responsible: Some(APP.into()),
        items: vec![
            (Service::FullDiskAccess, State::NotAllowed),
            (Service::Desktop, State::Allowed),
            (Service::Documents, State::NotAsked),
            (Service::Downloads, State::Allowed),
            (Service::AppleScript, State::Unknown),
            (Service::Accessibility, State::NotAllowed),
            (Service::ScreenRecording, State::Allowed),
        ],
        asking: None,
        handled: None,
        handled_recent: Vec::new(),
        applescript_remembered: false,
    }
}

#[test]
fn services_keys_labels_and_tcc_names() {
    let rows: Vec<_> = ALL
        .iter()
        .map(|s| (s.key(), s.label(), s.tcc_service()))
        .collect();
    assert_eq!(
        rows,
        [
            (
                "full_disk_access",
                "Full Disk Access",
                Some("kTCCServiceSystemPolicyAllFiles")
            ),
            (
                "desktop",
                "Desktop folder",
                Some("kTCCServiceSystemPolicyDesktopFolder")
            ),
            (
                "documents",
                "Documents folder",
                Some("kTCCServiceSystemPolicyDocumentsFolder")
            ),
            (
                "downloads",
                "Downloads folder",
                Some("kTCCServiceSystemPolicyDownloadsFolder")
            ),
            ("applescript", "Control other apps (AppleScript)", None),
            (
                "accessibility",
                "Accessibility (keys and clicks)",
                Some("kTCCServiceAccessibility")
            ),
            (
                "screen_recording",
                "Screen Recording",
                Some("kTCCServiceScreenCapture")
            ),
        ]
    );
    for s in ALL {
        assert_eq!(Service::from_key(s.key()), Some(s));
    }
    assert_eq!(Service::from_key("camera"), None);
}

#[test]
fn settings_urls() {
    let p = "x-apple.systempreferences:com.apple.preference.security?";
    let urls: Vec<_> = ALL.iter().map(|s| s.settings_url()).collect();
    assert_eq!(
        urls,
        [
            format!("{p}Privacy_AllFiles"),
            format!("{p}Privacy_FilesAndFolders"),
            format!("{p}Privacy_FilesAndFolders"),
            format!("{p}Privacy_FilesAndFolders"),
            format!("{p}Privacy_Automation"),
            format!("{p}Privacy_Accessibility"),
            format!("{p}Privacy_ScreenCapture"),
        ]
    );
}

#[test]
fn state_keys() {
    for (s, k) in [
        (State::Allowed, "allowed"),
        (State::NotAllowed, "not_allowed"),
        (State::NotAsked, "not_asked"),
        (State::Unknown, "unknown"),
    ] {
        assert_eq!(s.key(), k);
        assert_eq!(State::parse(k), s);
    }
    assert_eq!(State::parse("yes"), State::Unknown);
}

#[test]
fn preflight_codes() {
    assert_eq!(state_from_preflight(Some(0)), State::Allowed);
    assert_eq!(state_from_preflight(Some(1)), State::NotAllowed);
    assert_eq!(state_from_preflight(Some(2)), State::NotAsked);
    assert_eq!(state_from_preflight(Some(7)), State::Unknown);
    assert_eq!(state_from_preflight(None), State::Unknown);
}

#[test]
fn ae_codes() {
    assert_eq!(state_from_ae(0), State::Allowed);
    assert_eq!(state_from_ae(-1743), State::NotAllowed);
    assert_eq!(state_from_ae(-1744), State::NotAsked);
    assert_eq!(state_from_ae(-600), State::Unknown);
}

#[test]
fn report_uses_probe() {
    let probe = FakeProbe {
        codes: vec![
            ("kTCCServiceSystemPolicyAllFiles", 1),
            ("kTCCServiceSystemPolicyDesktopFolder", 0),
            ("kTCCServiceSystemPolicyDocumentsFolder", 2),
            ("kTCCServiceSystemPolicyDownloadsFolder", 0),
            ("kTCCServiceAccessibility", 1),
            ("kTCCServiceScreenCapture", 0),
        ],
        applescript: Some(State::Unknown),
        responsible: Some(APP.into()),
        ..FakeProbe::default()
    };
    assert_eq!(
        report(&probe, 1_765_400_000),
        Report {
            began: None,
            ..fixed()
        }
    );
    // AppleScript is not a TCC preflight: it is never asked for one.
    assert_eq!(probe.asked.borrow().len(), 6);
    let probe = FakeProbe {
        applescript: Some(State::NotAsked),
        ..FakeProbe::default()
    };
    let r = report(&probe, 1);
    assert_eq!(r.items[4], (Service::AppleScript, State::NotAsked));
}

#[test]
fn unknown_never_guessed() {
    let r = report(&FakeProbe::default(), 9);
    assert_eq!(r.checked_at, 9);
    assert_eq!(r.responsible, None);
    assert_eq!(r.items.len(), 7);
    for (s, st) in &r.items {
        assert_eq!(*st, State::Unknown, "{}", s.key());
    }
    assert!(render(&r).starts_with("Permissions (checked as unknown):\n"));
}

#[test]
fn json_round_trip() {
    let r = fixed();
    let v = r.to_json();
    assert_eq!(
        v,
        json!({
            "checked_at": 1_765_400_000u64,
            "began_ns": 12_345_678_901_234_567u64,
            "responsible": APP,
            "items": {
                "full_disk_access": "not_allowed",
                "desktop": "allowed",
                "documents": "not_asked",
                "downloads": "allowed",
                "applescript": "unknown",
                "accessibility": "not_allowed",
                "screen_recording": "allowed",
            },
        })
    );
    assert_eq!(Report::from_json(&v), Some(r));
    // A key a newer vrelay added is skipped; the items keep ALL's order.
    let r = Report::from_json(&json!({
        "checked_at": 3,
        "responsible": null,
        "items": {"camera": "allowed", "screen_recording": "allowed", "desktop": "not_asked"},
    }))
    .unwrap();
    assert_eq!(
        r.items,
        vec![
            (Service::Desktop, State::NotAsked),
            (Service::ScreenRecording, State::Allowed),
        ]
    );
    assert_eq!(Report::from_json(&json!({"items": {}})), None);
}

#[test]
fn render_exact() {
    assert_eq!(
        render(&fixed()),
        "Permissions (checked as Vitruvian Desktop Relay):\n\
         \x20 Full Disk Access: not allowed\n\
         \x20 Desktop folder: allowed\n\
         \x20 Documents folder: not asked yet\n\
         \x20 Downloads folder: allowed\n\
         \x20 Control other apps (AppleScript): unknown\n\
         \x20 Accessibility (keys and clicks): not allowed\n\
         \x20 Screen Recording: allowed\n"
    );
}

#[test]
fn render_names_the_app_or_the_program() {
    let mut r = fixed();
    r.items.clear();
    r.responsible = Some("/usr/local/bin/vrelay".into());
    assert_eq!(render(&r), "Permissions (checked as vrelay):\n");
    r.responsible = Some("/Applications/iTerm.app/Contents/MacOS/iTerm2".into());
    assert_eq!(render(&r), "Permissions (checked as iTerm):\n");
}

#[test]
fn render_not_set_up_hint() {
    let mut r = fixed();
    for (s, st) in r.items.iter_mut() {
        if matches!(
            s,
            Service::Desktop | Service::Documents | Service::Downloads
        ) {
            *st = State::NotAsked;
        }
    }
    let out = render(&r);
    assert!(
        out.ends_with(
            "  Screen Recording: allowed\n  \
             Not set up yet: run ~/.local/share/vrelay/vrelay permissions on this Mac.\n"
        ),
        "{out}"
    );
    // One folder answered: set up, whatever the rest say.
    assert!(!render(&fixed()).contains("Not set up yet"));
    // No folder items at all says nothing either.
    let mut r = fixed();
    r.items.retain(|(s, _)| *s == Service::ScreenRecording);
    assert!(!render(&r).contains("Not set up yet"));
}

#[test]
fn json_carries_what_is_being_asked_and_the_last_request_handled() {
    let mut r = fixed();
    r.asking = Some(AskingNow {
        id: Some("77".into()),
        items: vec![Service::Desktop, Service::AppleScript],
        since: 1_765_399_990,
    });
    r.handled = Some("0a1b2c3d4e5f6071".into());
    let v = r.to_json();
    assert_eq!(
        v["asking"],
        json!({"id": "77", "items": ["desktop", "applescript"], "since": 1_765_399_990u64})
    );
    assert_eq!(v["handled"], "0a1b2c3d4e5f6071");
    assert_eq!(Report::from_json(&v), Some(r.clone()));
    // The recent list (oldest first) rides along, and an older agent's file
    // (no list) still reads.
    r.handled_recent = vec!["aa".into(), "0a1b2c3d4e5f6071".into()];
    let v = r.to_json();
    assert_eq!(v["handled_recent"], json!(["aa", "0a1b2c3d4e5f6071"]));
    assert_eq!(Report::from_json(&v), Some(r.clone()));
    let mut old = v.clone();
    old.as_object_mut().unwrap().remove("handled_recent");
    assert_eq!(
        Report::from_json(&old).unwrap().handled_recent,
        Vec::<String>::new()
    );
    // An agent too old to name the request it is asking about still reads,
    // and nothing is made up for it on the way back out.
    let mut old = v.clone();
    old["asking"].as_object_mut().unwrap().remove("id");
    let back = Report::from_json(&old).unwrap();
    assert_eq!(back.asking.as_ref().unwrap().id, None);
    assert_eq!(back.asking.as_ref().unwrap().since, 1_765_399_990);
    assert_eq!(back.to_json()["asking"], old["asking"]);
    // Never more than eight, the newest ones.
    r.handled_recent = (0..12).map(|i| format!("{i:02}")).collect();
    let back = Report::from_json(&r.to_json()).unwrap();
    assert_eq!(
        back.handled_recent,
        (4..12).map(|i| format!("{i:02}")).collect::<Vec<_>>()
    );
    // Neither key when there is nothing to say.
    let v = fixed().to_json();
    assert!(
        v.get("asking").is_none()
            && v.get("handled").is_none()
            && v.get("handled_recent").is_none(),
        "{v}"
    );
}

#[test]
fn render_says_what_waits_for_an_answer() {
    let mut r = fixed();
    for (s, st) in r.items.iter_mut() {
        if matches!(
            s,
            Service::Desktop | Service::Documents | Service::Downloads
        ) {
            *st = State::NotAsked;
        }
    }
    r.asking = Some(AskingNow {
        id: None,
        items: vec![Service::Desktop, Service::AppleScript],
        since: 1,
    });
    let out = render(&r);
    assert!(
        out.ends_with(
            "  Screen Recording: allowed\n  \
             Waiting for an answer on the Mac: Desktop folder, Control other apps (AppleScript)\n"
        ),
        "{out}"
    );
    // The "not set up yet" hint is not shown while it is being set up.
    assert!(!out.contains("Not set up yet"), "{out}");
}

/// System Events that starts after `starts_after` checks (never if `None`),
/// recording what was done in order.
struct FakeSystemEvents {
    initial: State,
    starts_after: Option<u32>,
    checks: std::cell::Cell<u32>,
    launched: std::cell::Cell<bool>,
    log: RefCell<Vec<String>>,
    slept: std::cell::Cell<std::time::Duration>,
}

impl FakeSystemEvents {
    fn new(initial: State, starts_after: Option<u32>) -> Self {
        FakeSystemEvents {
            initial,
            starts_after,
            checks: Default::default(),
            launched: Default::default(),
            log: Default::default(),
            slept: Default::default(),
        }
    }
}

impl SystemEvents for FakeSystemEvents {
    fn state(&self) -> State {
        let n = self.checks.get();
        self.checks.set(n + 1);
        if self.initial != State::Unknown {
            return self.initial;
        }
        match self.starts_after {
            Some(k) if self.launched.get() && n >= k => State::NotAsked,
            _ => State::Unknown,
        }
    }
    fn launch(&self) {
        self.launched.set(true);
        self.log.borrow_mut().push("launch".into());
    }
    fn ask(&self) -> State {
        self.log.borrow_mut().push("ask".into());
        if self.launched.get() && self.starts_after.is_none() {
            State::Unknown
        } else {
            State::Allowed
        }
    }
    fn sleep(&self, d: std::time::Duration) {
        self.slept.set(self.slept.get() + d);
    }
}

#[test]
fn system_events_is_launched_before_asking_only_when_it_cannot_answer() {
    // Not running: launched first, waited for, then asked.
    let se = FakeSystemEvents::new(State::Unknown, Some(3));
    assert_eq!(ask_applescript_with(&se), State::Allowed);
    assert_eq!(*se.log.borrow(), vec!["launch", "ask"]);
    assert!(
        se.slept.get() < std::time::Duration::from_secs(1),
        "{:?}",
        se.slept
    );
    // Already answering: asked at once, nothing launched, no wait.
    for st in [State::NotAsked, State::Allowed, State::NotAllowed] {
        let se = FakeSystemEvents::new(st, None);
        ask_applescript_with(&se);
        assert_eq!(*se.log.borrow(), vec!["ask"], "{st:?}");
        assert_eq!(se.slept.get(), std::time::Duration::ZERO);
    }
    // Never starts: waits five seconds at most, asks anyway, says unknown.
    let se = FakeSystemEvents::new(State::Unknown, None);
    assert_eq!(ask_applescript_with(&se), State::Unknown);
    assert_eq!(*se.log.borrow(), vec!["launch", "ask"]);
    assert_eq!(
        se.slept.get(),
        std::time::Duration::from_secs(SYSTEM_EVENTS_START_SECS)
    );
}

/// The real macOS calls, read-only: no dialog can open from these. Every
/// service answers without a panic, and this process has a responsible
/// program on disk.
#[cfg(target_os = "macos")]
#[test]
fn system_probe_reads_every_service() {
    let probe = SystemProbe;
    for s in ALL {
        if let Some(t) = s.tcc_service() {
            let _ = state_from_preflight(probe.preflight(t));
        }
    }
    let _ = probe.applescript();
    let r = report(&probe, 1);
    assert_eq!(r.items.len(), 7);
    let who = probe.responsible().expect("a responsible program");
    assert!(who.starts_with('/'), "{who}");
}

// ------------------------------------------------------- the child probe

/// Every TCC service name the report reads.
fn tcc_names() -> Vec<&'static str> {
    ALL.into_iter().filter_map(Service::tcc_service).collect()
}

/// A probe that answers `code` for every TCC service.
fn all_codes(code: i32) -> FakeProbe {
    FakeProbe {
        codes: tcc_names().into_iter().map(|t| (t, code)).collect(),
        applescript: Some(State::Allowed),
        responsible: Some(APP.into()),
        ..FakeProbe::default()
    }
}

/// A stand-in for the child: answers from a queue, one per run, and counts
/// the runs.
struct FakeChild {
    answers: std::sync::Mutex<std::collections::VecDeque<Result<String, String>>>,
    runs: std::sync::atomic::AtomicUsize,
}

impl FakeChild {
    fn new(answers: Vec<Result<String, String>>) -> std::sync::Arc<FakeChild> {
        std::sync::Arc::new(FakeChild {
            answers: std::sync::Mutex::new(answers.into()),
            runs: std::sync::atomic::AtomicUsize::new(0),
        })
    }
    fn runs(&self) -> usize {
        self.runs.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl ProbeChild for FakeChild {
    fn run(&self) -> Result<String, String> {
        self.runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err("no more answers".into()))
    }
}

type Lines = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

fn logging() -> (crate::bridge::Log, Lines) {
    let lines: Lines = Default::default();
    let l = lines.clone();
    (
        std::sync::Arc::new(move |m: &str| l.lock().unwrap().push(m.to_string())),
        lines,
    )
}

/// One read the way the agent does it: a new probe over `child`.
fn read_through(child: &std::sync::Arc<FakeChild>, log: &crate::bridge::Log) -> Report {
    read_with(child, log, &Default::default())
}

/// [`read_through`], with the health kept across reads.
fn read_with(
    child: &std::sync::Arc<FakeChild>,
    log: &crate::bridge::Log,
    health: &std::sync::Arc<ProbeHealth>,
) -> Report {
    report(
        &ChildProbe::new(child.clone(), log.clone(), health.clone()),
        7,
    )
}

fn every_state(r: &Report) -> Vec<State> {
    r.items.iter().map(|(_, st)| *st).collect()
}

#[test]
fn probe_line_round_trips_and_reports_like_the_probe_itself() {
    let probe = FakeProbe {
        codes: vec![
            ("kTCCServiceSystemPolicyDesktopFolder", 0),
            ("kTCCServiceSystemPolicyDocumentsFolder", 2),
            ("kTCCServiceSystemPolicyDownloadsFolder", 1),
        ],
        applescript: Some(State::NotAsked),
        responsible: Some(APP.into()),
        ..FakeProbe::default()
    };
    let reading = ProbeReading::read(&probe);
    // Every service the report needs is in it, answered or null.
    assert_eq!(reading.preflight.len(), tcc_names().len());
    let line = reading.to_line();
    assert!(!line.contains('\n'), "{line}");
    assert_eq!(ProbeReading::parse(&line), Some(reading.clone()));
    assert_eq!(ProbeReading::parse(&format!("{line}\n")), Some(reading));
    assert_eq!(
        report(&ProbeReading::parse(&line).unwrap(), 7),
        report(&probe, 7)
    );
}

#[test]
fn a_good_child_line_maps_through_report() {
    let line = r#"{"preflight": {
        "kTCCServiceSystemPolicyAllFiles": 1,
        "kTCCServiceSystemPolicyDesktopFolder": 0,
        "kTCCServiceSystemPolicyDocumentsFolder": 2,
        "kTCCServiceSystemPolicyDownloadsFolder": 0,
        "kTCCServiceAccessibility": 1,
        "kTCCServiceScreenCapture": null},
      "applescript": "not_asked", "responsible": "/Apps/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay"}"#;
    let (log, lines) = logging();
    let child = FakeChild::new(vec![Ok(line.to_string())]);
    let r = read_through(&child, &log);
    assert_eq!(
        every_state(&r),
        vec![
            State::NotAllowed, // Full Disk Access
            State::Allowed,    // Desktop
            State::NotAsked,   // Documents
            State::Allowed,    // Downloads
            State::NotAsked,   // AppleScript
            State::NotAllowed, // Accessibility
            State::Unknown,    // Screen Recording: null
        ]
    );
    assert_eq!(
        r.responsible.as_deref(),
        Some("/Apps/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay")
    );
    assert_eq!(child.runs(), 1, "one child per read, however many items");
    assert!(lines.lock().unwrap().is_empty());
}

#[test]
fn a_failed_child_makes_everything_unknown_never_the_last_reading() {
    let good = ProbeReading::read(&all_codes(0)).to_line();
    let failures: Vec<(&str, Result<String, String>)> = vec![
        ("bad JSON", Ok("not json at all".into())),
        ("empty", Ok(String::new())),
        ("wrong shape", Ok(r#"{"preflight": 3}"#.into())),
        (
            "a code that is no number",
            Ok(good.replace(":0", ":\"zero\"")),
        ),
        ("non-zero exit", Err("exited with exit status: 1".into())),
        ("timeout", Err("no answer in 30s".into())),
        ("spawn failure", Err("could not start: No such file".into())),
    ];
    for (what, failure) in failures {
        let (log, lines) = logging();
        // The first read is good; the second fails and must not repeat it.
        let child = FakeChild::new(vec![Ok(good.clone()), failure]);
        let first = read_through(&child, &log);
        assert!(
            every_state(&first).iter().all(|s| *s == State::Allowed),
            "{what}: {first:?}"
        );
        assert_eq!(first.responsible.as_deref(), Some(APP));
        let second = read_through(&child, &log);
        assert!(
            every_state(&second).iter().all(|s| *s == State::Unknown),
            "{what}: {second:?}"
        );
        assert_eq!(second.responsible, None, "{what}");
        assert_eq!(child.runs(), 2, "{what}");
        assert_eq!(lines.lock().unwrap().len(), 1, "{what}: one log line");
    }
}

#[test]
fn the_failure_reason_is_logged() {
    let (log, lines) = logging();
    let child = FakeChild::new(vec![Err("no answer in 30s".into())]);
    read_through(&child, &log);
    let lines = lines.lock().unwrap();
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("no answer in 30s"), "{lines:?}");
}

#[test]
fn a_child_probe_runs_its_child_once_per_probe() {
    let (log, _) = logging();
    let child = FakeChild::new(vec![
        Ok(ProbeReading::read(&all_codes(0)).to_line()),
        Ok(ProbeReading::read(&all_codes(1)).to_line()),
    ]);
    let probe = ChildProbe::new(child.clone(), log.clone(), Default::default());
    assert_eq!(probe.preflight("kTCCServiceAccessibility"), Some(0));
    assert_eq!(probe.applescript(), State::Allowed);
    assert_eq!(probe.responsible().as_deref(), Some(APP));
    assert_eq!(child.runs(), 1);
    // The next read gets a new answer, not the first one.
    let r = read_through(&child, &log);
    assert!(every_state(&r)
        .iter()
        .zip(ALL)
        .all(|(st, s)| s == Service::AppleScript || *st == State::NotAllowed));
    assert_eq!(child.runs(), 2);
}

#[test]
fn no_answer_reading_is_all_unknown() {
    let r = report(&ProbeReading::none(), 1);
    assert!(every_state(&r).iter().all(|s| *s == State::Unknown));
    assert_eq!(r.responsible, None);
    assert_eq!(
        ProbeReading::parse(&ProbeReading::none().to_line()),
        Some(ProbeReading::none())
    );
}

#[test]
fn a_check_that_keeps_failing_logs_once_and_says_when_it_works_again() {
    let good = ProbeReading::read(&all_codes(0)).to_line();
    let (log, lines) = logging();
    let health: std::sync::Arc<ProbeHealth> = Default::default();
    let timeout = || Err("no answer in 30s".to_string());
    let child = FakeChild::new(vec![
        timeout(),
        timeout(),
        timeout(),
        // A new reason is logged.
        Err("exited with exit status: 1".into()),
        Err("exited with exit status: 1".into()),
        Ok(good.clone()),
        Ok(good.clone()),
        // And a failure after working is news again.
        timeout(),
    ]);
    let mut seen = Vec::new();
    for _ in 0..8 {
        read_with(&child, &log, &health);
        seen.push(lines.lock().unwrap().len());
    }
    assert_eq!(
        seen,
        vec![1, 1, 1, 2, 2, 3, 3, 4],
        "{:?}",
        lines.lock().unwrap()
    );
    let lines = lines.lock().unwrap();
    assert!(lines[0].contains("no answer in 30s"), "{lines:?}");
    assert!(lines[1].contains("exit status: 1"), "{lines:?}");
    assert!(lines[2].contains("works again"), "{lines:?}");
    assert!(lines[3].contains("no answer in 30s"), "{lines:?}");
}

#[test]
fn a_check_that_always_works_logs_nothing() {
    let good = ProbeReading::read(&all_codes(0)).to_line();
    let (log, lines) = logging();
    let health: std::sync::Arc<ProbeHealth> = Default::default();
    let child = FakeChild::new(vec![Ok(good.clone()), Ok(good.clone()), Ok(good)]);
    for _ in 0..3 {
        read_with(&child, &log, &health);
    }
    assert!(lines.lock().unwrap().is_empty());
}

// ---------------------------------------------- the real child runner

/// A command that runs `body` with `/bin/sh`. The script is only read by the
/// shell, never executed itself, so a thread forking while its file is still
/// open for writing cannot make the start fail with "text file busy".
fn stub(name: &str, body: &str) -> std::process::Command {
    let dir = crate::state::test_dir(&format!("probe-stub-{name}"));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("stub.sh");
    std::fs::write(&p, format!("{body}\n")).unwrap();
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.arg(p);
    cmd
}

const QUICK: std::time::Duration = std::time::Duration::from_millis(400);

#[test]
fn the_real_child_runner_returns_what_the_child_printed() {
    let good = ProbeReading::none().to_line();
    let mut cmd = stub("ok", &format!("echo '{good}'"));
    let text = run_probe_command(&mut cmd, std::time::Duration::from_secs(20)).unwrap();
    assert_eq!(ProbeReading::parse(&text), Some(ProbeReading::none()));
}

#[test]
fn the_real_child_runner_fails_on_a_non_zero_exit_even_with_a_good_line() {
    let good = ProbeReading::none().to_line();
    let mut cmd = stub("exit1", &format!("echo '{good}'; exit 1"));
    let err = run_probe_command(&mut cmd, std::time::Duration::from_secs(20)).unwrap_err();
    assert!(err.contains("exited with"), "{err}");
}

#[test]
fn the_real_child_runner_fails_on_output_that_is_not_text() {
    let mut cmd = stub("garbage", "printf '\\377\\376\\000{'");
    let err = run_probe_command(&mut cmd, std::time::Duration::from_secs(20)).unwrap_err();
    assert!(err.contains("not UTF-8"), "{err}");
    // Text that is not a reading is the parser's to refuse.
    let mut cmd = stub("junk", "echo 'hello'");
    let text = run_probe_command(&mut cmd, std::time::Duration::from_secs(20)).unwrap();
    assert_eq!(ProbeReading::parse(&text), None);
}

#[test]
fn the_real_child_runner_gives_up_on_a_child_that_does_not_answer() {
    let started = std::time::Instant::now();
    let mut cmd = stub("hang", "sleep 30");
    let err = run_probe_command(&mut cmd, QUICK).unwrap_err();
    assert!(err.contains("no answer in"), "{err}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(10),
        "waited {:?}",
        started.elapsed()
    );
}

#[test]
fn the_real_child_runner_fails_when_the_child_cannot_start() {
    let mut cmd = std::process::Command::new("/nonexistent/vrelay-probe-stub");
    let err = run_probe_command(&mut cmd, QUICK).unwrap_err();
    assert!(err.contains("could not start"), "{err}");
}

#[test]
fn the_agents_child_has_thirty_seconds() {
    assert_eq!(PROBE_TIMEOUT_SECS, 30);
}

// ------------------------------------- the remembered AppleScript answer

const NOT_RUNNING: Option<i32> = Some(macos_permissions::AE_TARGET_NOT_RUNNING);
const OTHER: &str = "/Apps/Other.app/Contents/MacOS/vrelay";

/// What the memory says AppleScript reads as, and whether that is remembered.
fn said(m: &AppleScriptMemory, who: Option<&str>, st: State, code: Option<i32>) -> (State, bool) {
    let a = m.resolve(who, st, code);
    (a.state, a.remembered)
}

#[test]
fn no_answer_because_system_events_is_not_running_gives_the_remembered_one() {
    for last in [State::Allowed, State::NotAllowed] {
        let m = AppleScriptMemory::default();
        // Read while System Events runs: a reading, not remembered.
        assert_eq!(said(&m, Some(APP), last, Some(0)), (last, false));
        // -600: System Events is not running.
        assert_eq!(
            said(&m, Some(APP), State::Unknown, NOT_RUNNING),
            (last, true)
        );
        assert_eq!(
            said(&m, Some(APP), State::Unknown, NOT_RUNNING),
            (last, true)
        );
    }
}

#[test]
fn not_running_with_nothing_remembered_is_unknown() {
    let m = AppleScriptMemory::default();
    assert_eq!(
        said(&m, Some(APP), State::Unknown, NOT_RUNNING),
        (State::Unknown, false)
    );
}

#[test]
fn not_asked_from_a_running_system_events_clears_the_remembered_answer() {
    let m = AppleScriptMemory::default();
    assert_eq!(
        said(&m, Some(APP), State::Allowed, Some(0)).0,
        State::Allowed
    );
    // `tccutil reset`: nothing is granted any more, and it says so.
    assert_eq!(
        said(&m, Some(APP), State::NotAsked, Some(-1744)),
        (State::NotAsked, false)
    );
    // So when System Events quits there is nothing to fall back to.
    assert_eq!(
        said(&m, Some(APP), State::Unknown, NOT_RUNNING),
        (State::Unknown, false)
    );
}

#[test]
fn other_failures_say_nothing_and_change_nothing() {
    let m = AppleScriptMemory::default();
    said(&m, Some(APP), State::Allowed, Some(0));
    for code in [None, Some(-1), Some(-609), Some(-1750), Some(600), Some(1)] {
        assert_eq!(
            said(&m, Some(APP), State::Unknown, code),
            (State::Unknown, false),
            "{code:?}"
        );
    }
    // Still held for the next -600.
    assert_eq!(
        said(&m, Some(APP), State::Unknown, NOT_RUNNING),
        (State::Allowed, true)
    );
    // A definite answer does replace it.
    assert_eq!(
        said(&m, Some(APP), State::NotAllowed, Some(-1743)).0,
        State::NotAllowed
    );
    assert_eq!(
        said(&m, Some(APP), State::Unknown, NOT_RUNNING),
        (State::NotAllowed, true)
    );
}

#[test]
fn another_identity_forgets_the_remembered_answer() {
    let m = AppleScriptMemory::default();
    said(&m, Some(APP), State::Allowed, Some(0));
    // The app moved or was renamed: macOS decides for someone else now.
    assert_eq!(
        said(&m, Some(OTHER), State::Unknown, NOT_RUNNING),
        (State::Unknown, false)
    );
    // And it is gone for good, even back at the first.
    assert_eq!(
        said(&m, Some(APP), State::Unknown, NOT_RUNNING),
        (State::Unknown, false)
    );
    // A read with no identity (it failed) neither uses nor clears it.
    said(&m, Some(APP), State::Allowed, Some(0));
    assert_eq!(
        said(&m, None, State::Unknown, NOT_RUNNING),
        (State::Unknown, false)
    );
    assert_eq!(
        said(&m, Some(APP), State::Unknown, NOT_RUNNING),
        (State::Allowed, true)
    );
}

#[test]
fn the_report_uses_the_remembered_answer_through_the_probe() {
    let memory = AppleScriptMemory::default();
    let mut fake = FakeProbe {
        applescript: Some(State::Allowed),
        applescript_code: Some(0),
        responsible: Some(APP.into()),
        ..FakeProbe::default()
    };
    let at = |fake: &FakeProbe| {
        let probe = RememberingProbe {
            inner: fake,
            memory: &memory,
        };
        let r = report(&probe, 1);
        let st = r
            .items
            .iter()
            .find(|(s, _)| *s == Service::AppleScript)
            .unwrap()
            .1;
        (st, r.applescript_remembered)
    };
    assert_eq!(at(&fake), (State::Allowed, false));
    // System Events quits: the check has no answer.
    fake.applescript = Some(State::Unknown);
    fake.applescript_code = NOT_RUNNING;
    assert_eq!(at(&fake), (State::Allowed, true));
    // Some other failure is not covered for.
    fake.applescript_code = Some(-1);
    assert_eq!(at(&fake), (State::Unknown, false));
    // Not asked, from a running System Events: cleared.
    fake.applescript = Some(State::NotAsked);
    fake.applescript_code = Some(-1744);
    assert_eq!(at(&fake), (State::NotAsked, false));
    fake.applescript = Some(State::Unknown);
    fake.applescript_code = NOT_RUNNING;
    assert_eq!(at(&fake), (State::Unknown, false));
    // Allowed again, then the app is renamed: forgotten.
    fake.applescript = Some(State::Allowed);
    fake.applescript_code = Some(0);
    assert_eq!(at(&fake), (State::Allowed, false));
    fake.applescript = Some(State::Unknown);
    fake.applescript_code = NOT_RUNNING;
    fake.responsible = Some(OTHER.into());
    assert_eq!(at(&fake), (State::Unknown, false));
}

#[test]
fn the_probe_line_carries_the_applescript_code() {
    let fake = FakeProbe {
        applescript: Some(State::Unknown),
        applescript_code: NOT_RUNNING,
        responsible: Some(APP.into()),
        ..FakeProbe::default()
    };
    let reading = ProbeReading::read(&fake);
    assert_eq!(reading.applescript_code, NOT_RUNNING);
    let line = reading.to_line();
    assert_eq!(ProbeReading::parse(&line), Some(reading));
    // A reading without the code (an older vrelay) has none.
    let old = r#"{"preflight": {}, "applescript": "unknown", "responsible": null}"#;
    assert_eq!(ProbeReading::parse(old).unwrap().applescript_code, None);
    // A code that is no number is no code; the rest of the reading is kept.
    for bad in [r#""x""#, "1.5", "99999999999", "[]", "true"] {
        let line = format!(
            r#"{{"preflight": {{"kTCCServiceAccessibility": 0}}, "applescript": "allowed", "applescript_code": {bad}, "responsible": "/a"}}"#
        );
        let r = ProbeReading::parse(&line).unwrap_or_else(|| panic!("{bad} rejected the line"));
        assert_eq!(r.applescript_code, None, "{bad}");
        assert_eq!(r.applescript, State::Allowed, "{bad}");
        assert_eq!(r.responsible.as_deref(), Some("/a"), "{bad}");
        assert_eq!(r.preflight.get("kTCCServiceAccessibility"), Some(&Some(0)));
    }
}

/// One Apple Event check gives both the state and the code, so they cannot
/// disagree.
#[test]
fn a_probe_reading_asks_applescript_once() {
    struct Flaky(std::cell::Cell<u32>);
    impl Probe for Flaky {
        fn preflight(&self, _: &str) -> Option<i32> {
            None
        }
        // Answers differently every time it is asked.
        fn applescript(&self) -> State {
            self.0.set(self.0.get() + 1);
            State::Unknown
        }
        fn applescript_code(&self) -> Option<i32> {
            self.0.set(self.0.get() + 1);
            NOT_RUNNING
        }
        fn applescript_reading(&self) -> (State, Option<i32>) {
            self.0.set(self.0.get() + 1);
            (State::Allowed, Some(0))
        }
        fn responsible(&self) -> Option<String> {
            None
        }
    }
    let p = Flaky(std::cell::Cell::new(0));
    let r = ProbeReading::read(&p);
    assert_eq!(
        (r.applescript, r.applescript_code),
        (State::Allowed, Some(0))
    );
    assert_eq!(p.0.get(), 1);
    // And through the memory: one reading too.
    let memory = AppleScriptMemory::default();
    p.0.set(0);
    let a = RememberingProbe {
        inner: &p,
        memory: &memory,
    }
    .applescript_answer();
    assert_eq!(a.state, State::Allowed);
    assert_eq!(p.0.get(), 1);
}

#[test]
fn the_render_says_a_remembered_answer_may_be_old() {
    let mut r = fixed();
    let plain = render(&r);
    assert!(!plain.contains("System Events was running"), "{plain}");
    r.applescript_remembered = true;
    let text = render(&r);
    // Only AppleScript's line, and only when it is remembered.
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("last checked while System Events was running"))
        .collect();
    assert_eq!(
        lines,
        vec!["  Control other apps (AppleScript): unknown (last checked while System Events was running)"]
    );
    // The key is only in the JSON when it is true, and round-trips.
    assert_eq!(r.to_json()["applescript_remembered"], true);
    assert_eq!(Report::from_json(&r.to_json()), Some(r.clone()));
    r.applescript_remembered = false;
    assert!(r.to_json().get("applescript_remembered").is_none());
    assert_eq!(Report::from_json(&r.to_json()), Some(r));
    // An older report (no key) is not remembered.
    let old = serde_json::json!({"checked_at": 5, "responsible": null, "items": {}});
    assert!(!Report::from_json(&old).unwrap().applescript_remembered);
}

// ------------------------------------------------------- blocked_hint

const HOME: &str = "/Users/me";

fn hint(pane: &str) -> String {
    format!(
        "\n\nmacOS blocked this on the Mac. To allow it: System Settings → Privacy & Security → {pane} → Vitruvian Desktop Relay, or run vrelay permissions on the Mac."
    )
}

fn blocked(tool: &str, args: serde_json::Value, text: &str, r: Option<&Report>) -> Option<String> {
    blocked_hint(tool, &args, text, r, std::path::Path::new(HOME))
}

/// A report in which everything is switched on.
fn all_allowed() -> Report {
    let mut r = fixed();
    for (_, st) in &mut r.items {
        *st = State::Allowed;
    }
    r
}

#[test]
fn hint_for_desktop_path() {
    let got = blocked(
        "read_file",
        json!({"path": "/Users/me/Desktop/notes.txt"}),
        "Error: EPERM: operation not permitted, open '/Users/me/Desktop/notes.txt'",
        Some(&fixed_with(Service::Desktop, State::NotAllowed)),
    );
    assert_eq!(got, Some(hint("Files & Folders")));
    // Each of the arguments and each of the three folders counts.
    for (arg, dir) in [
        ("source", "Documents"),
        ("destination", "Downloads"),
        ("directory", "Desktop"),
    ] {
        let a = json!({ arg: format!("{HOME}/{dir}/x") });
        assert_eq!(
            blocked("move_file", a, "Operation not permitted", None),
            Some(hint("Files & Folders")),
            "{arg}"
        );
    }
    // A leading `~/` is the home folder, as the tools read it.
    assert_eq!(
        blocked("read_file", json!({"path": "~/Documents/a"}), "EPERM", None),
        Some(hint("Files & Folders"))
    );
}

#[test]
fn hint_for_osascript() {
    let got = blocked(
        "start_process",
        json!({"command": "osascript -e 'tell application \"Finder\" to quit'"}),
        "Operation not permitted",
        Some(&fixed()),
    );
    assert_eq!(got, Some(hint("Automation")));
}

#[test]
fn hint_for_screencapture() {
    let got = blocked(
        "start_process",
        json!({"command": "screencapture -x /tmp/a.png"}),
        "screencapture: Operation not permitted",
        Some(&fixed_with(Service::ScreenRecording, State::NotAllowed)),
    );
    assert_eq!(got, Some(hint("Screen & System Audio Recording")));
}

#[test]
fn hint_falls_back_to_full_disk() {
    // A path outside the three folders, a command that is neither, and no
    // arguments at all.
    for args in [
        json!({"path": "/Users/me/Library/Mail/x"}),
        json!({"path": "/Users/me/Desktopish/x"}),
        json!({"command": "ls ~/Library/Messages"}),
        json!({}),
        json!({"path": 7}),
    ] {
        assert_eq!(
            blocked("x", args.clone(), "ls: Operation not permitted", None),
            Some(hint("Full Disk Access")),
            "{args}"
        );
    }
    // A path that climbs out of Desktop is not in it.
    assert_eq!(
        blocked(
            "read_file",
            json!({"path": "/Users/me/Desktop/../Library/x"}),
            "EPERM",
            None
        ),
        Some(hint("Full Disk Access"))
    );
}

#[test]
fn hint_goes_by_the_matched_service_only() {
    // Desktop is allowed but Full Disk Access is not: a Desktop path is
    // not blamed on anything.
    let r = fixed_with(Service::Desktop, State::Allowed);
    assert_eq!(
        blocked(
            "read_file",
            json!({"path": "/Users/me/Desktop/a"}),
            "EPERM",
            Some(&r)
        ),
        None
    );
    // Every state but allowed still gets the hint.
    for st in [State::NotAllowed, State::NotAsked, State::Unknown] {
        let r = fixed_with(Service::Desktop, st);
        assert!(
            blocked(
                "read_file",
                json!({"path": "/Users/me/Desktop/a"}),
                "EPERM",
                Some(&r)
            )
            .is_some(),
            "{st:?}"
        );
    }
}

#[test]
fn no_hint_when_allowed() {
    let r = all_allowed();
    for args in [
        json!({"path": "/Users/me/Desktop/a"}),
        json!({"command": "osascript -e 1"}),
        json!({"command": "screencapture a.png"}),
        json!({}),
    ] {
        assert_eq!(
            blocked("x", args.clone(), "Operation not permitted", Some(&r)),
            None,
            "{args}"
        );
    }
}

#[test]
fn no_hint_without_eperm() {
    assert_eq!(
        blocked(
            "read_file",
            json!({"path": "/Users/me/Desktop/a"}),
            "No such file or directory",
            None
        ),
        None
    );
    assert_eq!(blocked("x", json!({}), "", None), None);
}

#[test]
fn hint_appended_once() {
    let text = format!("EPERM: nope{}", hint("Full Disk Access"));
    assert_eq!(blocked("x", json!({}), &text, None), None);
    // Even when the person's own words sit after it.
    let text = format!("{text}\nmore");
    assert_eq!(blocked("x", json!({}), &text, None), None);
}

/// [`fixed`] with every service allowed except `s`, which is `st`.
fn fixed_with(s: Service, st: State) -> Report {
    let mut r = all_allowed();
    for (k, v) in &mut r.items {
        if *k == s {
            *v = st;
        }
    }
    r
}

#[test]
fn hint_for_the_real_desktop_commander_refusal() {
    let text = "Error: EPERM: operation not permitted, open '/Users/me/Desktop/a.txt'";
    assert_eq!(
        blocked(
            "read_file",
            json!({"path": "/Users/me/Desktop/a.txt"}),
            text,
            None
        ),
        Some(hint("Files & Folders"))
    );
    // A shell's refusal leads with the command's name.
    assert_eq!(
        blocked(
            "start_process",
            json!({"command": "ls ~/Library/Mail"}),
            "ls: /Users/me/Library/Mail: Operation not permitted\n",
            None
        ),
        Some(hint("Full Disk Access"))
    );
}

#[test]
fn no_hint_for_the_words_deep_in_a_long_text() {
    // A source file that mentions EPERM, far from its start.
    let body = format!(
        "{}\nif (e.code === 'EPERM') {{ retry(); }}\n",
        "x".repeat(600)
    );
    assert_eq!(
        blocked(
            "read_file",
            json!({"path": "/Users/me/Desktop/a.js"}),
            &body,
            None
        ),
        None
    );
    // Just inside the window still counts; just outside does not.
    let inside = format!("{} EPERM", "x".repeat(BLOCKED_LOOK_BYTES - 6));
    let outside = format!("{} EPERM", "x".repeat(BLOCKED_LOOK_BYTES));
    assert!(blocked("x", json!({}), &inside, None).is_some());
    assert_eq!(blocked("x", json!({}), &outside, None), None);
    // A multi-byte character across the window's edge does not panic.
    let wide = format!("{}日本語 EPERM", "é".repeat(BLOCKED_LOOK_BYTES / 2 - 1));
    let _ = blocked("x", json!({}), &wide, None);
}

#[test]
fn eperm_counts_only_as_a_whole_word() {
    for text in [
        "XEPERM",
        "EPERMX",
        "EPERM_X",
        "9EPERM",
        "NOEPERMISSION",
        "PREEPERM",
    ] {
        assert_eq!(blocked("x", json!({}), text, None), None, "{text}");
    }
    for text in [
        "EPERM",
        "(EPERM)",
        "Error: EPERM: no",
        "code=EPERM,",
        "EPERM\n",
    ] {
        assert!(blocked("x", json!({}), text, None).is_some(), "{text}");
    }
}

/// osascript's own refusal (error -1743) says neither EPERM nor "operation
/// not permitted". It is AppleScript's switch whatever the call was given.
const APPLE_EVENTS_REFUSAL: &str =
    "36:52: execution error: Not authorized to send Apple events to Finder. (-1743)";

#[test]
fn hint_for_the_real_applescript_refusal() {
    for args in [
        json!({"command": "osascript -e 'tell application \"Finder\" to quit'"}),
        json!({"command": "/bin/sh run.sh"}),
        json!({"path": "/Users/me/Desktop/a.scpt"}),
        json!({}),
    ] {
        assert_eq!(
            blocked("start_process", args.clone(), APPLE_EVENTS_REFUSAL, None),
            Some(hint("Automation")),
            "{args}"
        );
    }
    // Any case, as a shell may print it.
    assert_eq!(
        blocked("x", json!({}), "not authorized to send apple events", None),
        Some(hint("Automation"))
    );
    // Not when AppleScript is allowed.
    let r = fixed_with(Service::AppleScript, State::Allowed);
    assert_eq!(
        blocked("x", json!({}), APPLE_EVENTS_REFUSAL, Some(&r)),
        None
    );
    assert!(blocked(
        "x",
        json!({}),
        APPLE_EVENTS_REFUSAL,
        Some(&fixed_with(Service::AppleScript, State::NotAllowed))
    )
    .is_some());
    // Only near the start, as for EPERM.
    let marker = "Not authorized to send Apple events";
    let inside = format!("{}{marker}", "x".repeat(BLOCKED_LOOK_BYTES - marker.len()));
    let outside = format!("{}{marker}", "x".repeat(BLOCKED_LOOK_BYTES));
    assert_eq!(
        blocked("x", json!({}), &inside, None),
        Some(hint("Automation"))
    );
    assert_eq!(blocked("x", json!({}), &outside, None), None);
}

/// The setup window's names for the services and the states.
#[test]
fn the_setup_window_names_every_service_and_state() {
    let want = [
        (Service::FullDiskAccess, "full_disk_access"),
        (Service::Desktop, "desktop_folder"),
        (Service::Documents, "documents_folder"),
        (Service::Downloads, "downloads_folder"),
        (Service::AppleScript, "automation"),
        (Service::Accessibility, "accessibility"),
        (Service::ScreenRecording, "screen_recording"),
    ];
    assert_eq!(want.len(), ALL.len());
    for (s, key) in want {
        assert_eq!(s.mac_permission_key(), key);
        assert_eq!(Service::from_mac_permission_key(key), Some(s));
    }
    // The agent's own names are not the window's.
    for k in [
        "desktop",
        "documents",
        "downloads",
        "applescript",
        "",
        "Desktop",
    ] {
        assert_eq!(Service::from_mac_permission_key(k), None, "{k}");
    }
    for (st, w) in [
        (State::Allowed, "granted"),
        (State::NotAllowed, "denied"),
        (State::NotAsked, "not_determined"),
        (State::Unknown, "unknown"),
    ] {
        assert_eq!(st.wire(), w);
    }
}
