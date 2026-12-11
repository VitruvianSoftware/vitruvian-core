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

//! `GET /v1/permissions`: this agent's own macOS privacy permissions, for the
//! menu app's permissions window. (Claude Code's permission prompts are
//! `permission.rs`; this is about what macOS lets the agent do.)
//!
//! A menu app can't read another process's permissions, so the agent checks
//! its own with the shared `//packages/macos-permissions/rust` crate and serves
//! them in the JSON the Swift `MacPermissions` package's
//! `HelperPermissionReport` decodes (not the crate's own `Report`, which is
//! vrelay's status-file shape). Every check only looks; reading this never
//! makes macOS ask. Answered to this Mac only (loopback), with no token: it
//! says which permissions the agent holds, which is nobody else's business.
//!
//! The agent never reads macOS in its own process. A long-running app gets
//! the answers macOS gave it at its first read (measured on macOS 27.2,
//! 2026-12-11), so a grant would never turn green. Each request runs the
//! agent's own executable as `--permissions-probe`, a short-lived child that
//! reads once and prints one line of JSON ([`probe_line`]); if the child
//! fails, every service reads unknown, never an older answer.

use std::time::Duration;

use macos_permissions::{self as perms, Service, State};
use vitruvian_remote_macagent_metrics::json::{JsonObject, JsonValue};

use crate::http_util::{is_loopback_addr, log_line, HttpRequest, HttpResponse};
use crate::mcp::is_loopback_host;

/// The app the agent scripts for key presses (presenter mode, IINA, the
/// media players it looks for). Its Automation row reads unknown while it
/// isn't running.
pub const SYSTEM_EVENTS_BUNDLE_ID: &str = "com.apple.systemevents";

/// The checks behind the report, so a test can stand in for macOS.
pub trait Checks {
    fn preflight(&self, service: Service) -> State;
    fn automation(&self, bundle_id: &str) -> State;
    fn responsible_path(&self) -> Option<String>;
}

/// macOS itself, through the shared crate. Its Accessibility and Screen
/// Recording preflights fall back to `AXIsProcessTrusted` and
/// `CGPreflightScreenCaptureAccess` when TCC doesn't answer.
pub struct LiveChecks;

impl Checks for LiveChecks {
    fn preflight(&self, service: Service) -> State {
        perms::preflight(service)
    }
    fn automation(&self, bundle_id: &str) -> State {
        perms::automation(bundle_id)
    }
    fn responsible_path(&self) -> Option<String> {
        perms::responsible_path().map(|p| p.to_string_lossy().into_owned())
    }
}

/// The Swift package's name for a state (`PermissionStatus` raw values).
pub fn wire_status(state: State) -> &'static str {
    match state {
        State::Allowed => "granted",
        State::NotAllowed => "denied",
        State::NotAsked => "not_determined",
        State::Unknown => "unknown",
    }
}

/// What `/v1/permissions` serves: each permission's Swift `MacPermission`
/// raw value and its status, and the process macOS holds responsible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionsReport {
    pub entries: Vec<(&'static str, State)>,
    pub responsible_path: Option<String>,
}

impl PermissionsReport {
    /// `{"services":[{"service":…,"status":…}],"responsible_path":…}`, the
    /// path left out when there is none.
    pub fn to_json(&self) -> String {
        let services = self
            .entries
            .iter()
            .map(|(service, state)| {
                let mut entry = JsonObject::new();
                entry.push("service", JsonValue::Str(service.to_string()));
                entry.push("status", JsonValue::Str(wire_status(*state).to_string()));
                entry.into_value()
            })
            .collect();
        let mut obj = JsonObject::new();
        obj.push("services", JsonValue::Array(services));
        if let Some(path) = &self.responsible_path {
            obj.push("responsible_path", JsonValue::Str(path.clone()));
        }
        obj.into_value().to_json_string()
    }
}

/// The hidden flag that makes the agent binary read its permissions once,
/// print [`probe_line`] and exit.
pub const PROBE_FLAG: &str = "--permissions-probe";

/// How long the child has to answer before it is killed.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// The permissions the child reads, by the menu app's names, in the order the
/// menu app lists them. Local Network is not one: no API reads it without
/// risking a prompt, so it is always unknown.
pub const PROBED: [&str; 4] = [
    "full_disk_access",
    "screen_recording",
    "accessibility",
    "automation",
];

/// The five permissions the agent uses, in the order the menu app lists them.
pub fn report_with(checks: &dyn Checks) -> PermissionsReport {
    PermissionsReport {
        entries: vec![
            (
                "full_disk_access",
                checks.preflight(Service::FullDiskAccess),
            ),
            ("screen_recording", checks.preflight(Service::ScreenCapture)),
            ("accessibility", checks.preflight(Service::Accessibility)),
            // Read in the child with the rest (one place, one process), not
            // because Automation is cached: it asks macOS afresh every time.
            ("automation", checks.automation(SYSTEM_EVENTS_BUNDLE_ID)),
            // No API reads Local Network, and the probe that could makes
            // macOS ask; the menu app says macOS asks on first use.
            ("local_network", State::Unknown),
        ],
        responsible_path: checks.responsible_path(),
    }
}

/// What `--permissions-probe` prints: one line of JSON mapping each of
/// [`PROBED`] to its state key (`allowed`, `not_allowed`, `not_asked`,
/// `unknown`). Reads through `checks`, here, in this fresh process.
pub fn probe_line(checks: &dyn Checks) -> String {
    let report = report_with(checks);
    let mut obj = JsonObject::new();
    for (name, state) in report.entries.iter().filter(|(n, _)| PROBED.contains(n)) {
        obj.push(*name, JsonValue::Str(state.key().to_string()));
    }
    obj.into_value().to_json_string()
}

/// The reverse of [`probe_line`]: `None` unless it is exactly a JSON object
/// naming every one of [`PROBED`] with a state key.
pub fn parse_probe_line(text: &str) -> Option<Vec<(&'static str, State)>> {
    let value = JsonValue::parse(text.trim()).ok()?;
    let obj = value.as_object()?;
    PROBED
        .iter()
        .map(|name| {
            let key = obj.get(name)?.as_str()?;
            let state = State::parse(key);
            // `State::parse` maps anything unrecognised to unknown; refuse
            // those, so garbage is told apart from a real "unknown".
            (state.key() == key).then_some((*name, state))
        })
        .collect()
}

/// Runs the child and returns what it printed, or why it could not: the real
/// one is [`SystemProbeRunner`], a test passes its own.
pub trait ProbeRunner {
    fn run(&self) -> Result<String, String>;
}

/// An executable run as the probe child, killed after `timeout`. The real
/// one ([`SystemProbeRunner::new`]) is this executable with [`PROBE_FLAG`] as
/// a child (so macOS still decides for this app) and [`PROBE_TIMEOUT`]; a test
/// points it at something else.
pub struct SystemProbeRunner {
    exe: Option<std::path::PathBuf>,
    args: Vec<String>,
    timeout: Duration,
}

impl SystemProbeRunner {
    pub fn new() -> SystemProbeRunner {
        SystemProbeRunner {
            exe: std::env::current_exe().ok(),
            args: vec![PROBE_FLAG.to_string()],
            timeout: PROBE_TIMEOUT,
        }
    }
}

impl Default for SystemProbeRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl ProbeRunner for SystemProbeRunner {
    fn run(&self) -> Result<String, String> {
        let exe = self.exe.as_ref().ok_or("no path to itself")?;
        let exe = exe.to_string_lossy().into_owned();
        let (stdout, _stderr, err) =
            crate::sampler::run_tool_within(self.timeout, &exe, &self.args, None);
        match err {
            None => Ok(stdout),
            Some(why) => Err(why),
        }
    }
}

/// What one run of the child gave: the four probed states (Automation already
/// settled against what the agent remembers), or `None` when it failed.
type Probed = Option<Vec<(&'static str, State)>>;

#[derive(Default)]
struct Flight {
    running: bool,
    /// How many requests are waiting for the run (tests wait on this).
    waiting: usize,
    /// Counts finished runs; a waiter wants one past the count it saw.
    finished: u64,
    /// The result of run number `finished`, kept only so waiters of that run
    /// can take it: the next request starts a new run.
    result: Probed,
    /// The last definite Automation answer (allowed or not allowed). In
    /// memory only, so a restart forgets it.
    automation: Option<State>,
}

/// Runs the probe child one at a time. A request that arrives while a child
/// is running waits for it and shares its result; one that arrives when none
/// is running starts the next. Nothing is kept past the end of a run (but the
/// last definite Automation answer), so a report is never older than the
/// request that began the run it shares.
pub struct Prober {
    flight: std::sync::Mutex<Flight>,
    done: std::sync::Condvar,
}

impl Prober {
    pub const fn new() -> Prober {
        Prober {
            flight: std::sync::Mutex::new(Flight {
                running: false,
                waiting: 0,
                finished: 0,
                result: None,
                automation: None,
            }),
            done: std::sync::Condvar::new(),
        }
    }

    /// Automation reads unknown whenever System Events is not running (macOS
    /// answers -600), which is most of the time. So the last definite answer
    /// is reported when a fresh read is unknown. A fresh not-asked clears it
    /// (the person reset it), and a fresh definite answer replaces it.
    fn settle_automation(remembered: &mut Option<State>, fresh: State) -> State {
        match fresh {
            State::Allowed | State::NotAllowed => {
                *remembered = Some(fresh);
                fresh
            }
            State::NotAsked => {
                *remembered = None;
                fresh
            }
            State::Unknown => remembered.unwrap_or(State::Unknown),
        }
    }

    /// Ends a run: stores `result` for the waiters and lets the next request
    /// start a run.
    fn finish(&self, result: Probed) {
        let mut flight = self.flight.lock().unwrap_or_else(|e| e.into_inner());
        flight.result = result;
        flight.finished += 1;
        flight.running = false;
        self.done.notify_all();
    }

    fn probe(&self, runner: &dyn ProbeRunner, log: &dyn Fn(&str)) -> Probed {
        {
            let mut flight = self.flight.lock().unwrap_or_else(|e| e.into_inner());
            if flight.running {
                let seen = flight.finished;
                flight.waiting += 1;
                while flight.finished == seen {
                    flight = self.done.wait(flight).unwrap_or_else(|e| e.into_inner());
                }
                flight.waiting -= 1;
                return flight.result.clone();
            }
            flight.running = true;
        }

        // If the runner panics, the waiters get "failed", not a hang.
        struct OnPanic<'a>(&'a Prober, bool);
        impl Drop for OnPanic<'_> {
            fn drop(&mut self) {
                if !self.1 {
                    self.0.finish(None);
                }
            }
        }
        let mut guard = OnPanic(self, false);

        let mut result = match runner.run() {
            Ok(text) => parse_probe_line(&text).or_else(|| {
                log("permission check: the check printed something unreadable");
                None
            }),
            Err(why) => {
                log(&format!("permission check failed: {why}"));
                None
            }
        };
        // A failed child is not a fresh read: nothing is remembered or
        // reported from it, everything reads unknown.
        if let Some(entries) = result.as_mut() {
            let mut flight = self.flight.lock().unwrap_or_else(|e| e.into_inner());
            for (name, state) in entries.iter_mut() {
                if *name == "automation" {
                    *state = Prober::settle_automation(&mut flight.automation, *state);
                }
            }
        }
        self.finish(result.clone());
        guard.1 = true;
        result
    }

    /// The report built from one shared run of `runner`. If the child fails,
    /// times out or prints something unreadable, every service reads unknown
    /// and one line is logged. The responsible path is passed in: it does not
    /// go stale.
    pub fn report(
        &self,
        runner: &dyn ProbeRunner,
        responsible_path: Option<String>,
        log: &dyn Fn(&str),
    ) -> PermissionsReport {
        let mut entries: Vec<(&'static str, State)> = match self.probe(runner, log) {
            Some(entries) => entries,
            None => PROBED.iter().map(|n| (*n, State::Unknown)).collect(),
        };
        entries.push(("local_network", State::Unknown));
        PermissionsReport {
            entries,
            responsible_path,
        }
    }
}

impl Default for Prober {
    fn default() -> Self {
        Self::new()
    }
}

/// The one prober the running agent uses, so its requests share runs.
static PROBER: Prober = Prober::new();

/// As [`Prober::report`] on a fresh prober (nothing remembered, nothing shared).
pub fn report_via(
    runner: &dyn ProbeRunner,
    responsible_path: Option<String>,
    log: &dyn Fn(&str),
) -> PermissionsReport {
    Prober::new().report(runner, responsible_path, log)
}

pub fn current_report() -> PermissionsReport {
    let responsible = LiveChecks.responsible_path();
    PROBER.report(&SystemProbeRunner::new(), responsible, &|m| log_line(m))
}

/// The hidden probe mode: reads once, prints the line, for `main` to exit on.
pub fn run_probe() {
    println!("{}", probe_line(&LiveChecks));
}

/// Loopback callers only, checked before the method so nobody else learns
/// even that the route exists. A `Host` header, when there is one, must name
/// this Mac too: a web page that rebinds its own name to 127.0.0.1 still
/// sends that name.
pub fn handle_permissions(req: &HttpRequest) -> HttpResponse {
    if !is_loopback_addr(&req.remote_addr) {
        return HttpResponse::error(403, "permissions are only answered on this Mac");
    }
    if let Some(host) = req.header_opt("Host") {
        if !is_loopback_host(host) {
            return HttpResponse::error(403, "permissions need a loopback Host header");
        }
    }
    if req.method != "GET" && req.method != "HEAD" {
        return HttpResponse::method_not_allowed("GET, HEAD");
    }
    HttpResponse::json_str(200, &current_report().to_json())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct FakeChecks {
        preflighted: RefCell<Vec<Service>>,
        automated: RefCell<Vec<String>>,
    }

    impl Checks for FakeChecks {
        fn preflight(&self, service: Service) -> State {
            self.preflighted.borrow_mut().push(service);
            match service {
                Service::FullDiskAccess => State::NotAllowed,
                Service::ScreenCapture => State::Allowed,
                Service::Accessibility => State::NotAsked,
                _ => State::Unknown,
            }
        }
        fn automation(&self, bundle_id: &str) -> State {
            self.automated.borrow_mut().push(bundle_id.to_string());
            State::Unknown
        }
        fn responsible_path(&self) -> Option<String> {
            Some("/Agent.app/Contents/MacOS/vitruvian-remote-agent".to_string())
        }
    }

    #[test]
    fn report_lists_the_five_services_from_their_own_checks() {
        let fake = FakeChecks::default();
        let report = report_with(&fake);
        assert_eq!(
            report.entries,
            vec![
                ("full_disk_access", State::NotAllowed),
                ("screen_recording", State::Allowed),
                ("accessibility", State::NotAsked),
                ("automation", State::Unknown),
                ("local_network", State::Unknown),
            ]
        );
        assert_eq!(
            report.responsible_path.as_deref(),
            Some("/Agent.app/Contents/MacOS/vitruvian-remote-agent")
        );
        assert_eq!(
            *fake.preflighted.borrow(),
            vec![
                Service::FullDiskAccess,
                Service::ScreenCapture,
                Service::Accessibility
            ]
        );
        assert_eq!(
            *fake.automated.borrow(),
            vec!["com.apple.systemevents".to_string()]
        );
    }

    struct Runner(Result<String, String>);
    impl ProbeRunner for Runner {
        fn run(&self) -> Result<String, String> {
            self.0.clone()
        }
    }

    fn read(runner: Result<String, String>) -> (PermissionsReport, Vec<String>) {
        let logged = RefCell::new(Vec::new());
        let report = report_via(&Runner(runner), Some("/A.app".into()), &|m| {
            logged.borrow_mut().push(m.to_string())
        });
        (report, logged.into_inner())
    }

    fn all_unknown() -> Vec<(&'static str, State)> {
        vec![
            ("full_disk_access", State::Unknown),
            ("screen_recording", State::Unknown),
            ("accessibility", State::Unknown),
            ("automation", State::Unknown),
            ("local_network", State::Unknown),
        ]
    }

    #[test]
    fn the_probe_line_round_trips_into_the_five_services() {
        let line = probe_line(&FakeChecks::default());
        assert_eq!(
            line,
            r#"{"full_disk_access":"not_allowed","screen_recording":"allowed","accessibility":"not_asked","automation":"unknown"}"#
        );
        let (report, logged) = read(Ok(format!("{line}\n")));
        assert!(logged.is_empty(), "{logged:?}");
        assert_eq!(
            report.entries,
            vec![
                ("full_disk_access", State::NotAllowed),
                ("screen_recording", State::Allowed),
                ("accessibility", State::NotAsked),
                ("automation", State::Unknown),
                ("local_network", State::Unknown),
            ]
        );
        assert_eq!(report.responsible_path.as_deref(), Some("/A.app"));
    }

    #[test]
    fn a_child_that_fails_reads_unknown_and_logs_once() {
        for why in ["x: no answer within 2s", "exit status 1"] {
            let (report, logged) = read(Err(why.to_string()));
            assert_eq!(report.entries, all_unknown());
            assert_eq!(logged, vec![format!("permission check failed: {why}")]);
        }
    }

    #[test]
    fn unreadable_output_reads_unknown_never_granted() {
        for text in [
            "",
            "garbage",
            "[]",
            r#"{"full_disk_access":"allowed"}"#,
            r#"{"full_disk_access":"granted","screen_recording":"allowed","accessibility":"allowed","automation":"allowed"}"#,
            r#"{"full_disk_access":1,"screen_recording":"allowed","accessibility":"allowed","automation":"allowed"}"#,
        ] {
            let (report, logged) = read(Ok(text.to_string()));
            assert_eq!(report.entries, all_unknown(), "{text}");
            assert_eq!(logged.len(), 1, "{text}");
        }
    }

    #[test]
    fn the_report_json_is_unchanged_when_the_child_answers() {
        let line = r#"{"full_disk_access":"allowed","screen_recording":"allowed","accessibility":"allowed","automation":"not_asked"}"#;
        let (report, _) = read(Ok(line.to_string()));
        assert_eq!(
            report.to_json(),
            r#"{"services":[{"service":"full_disk_access","status":"granted"},{"service":"screen_recording","status":"granted"},{"service":"accessibility","status":"granted"},{"service":"automation","status":"not_determined"},{"service":"local_network","status":"unknown"}],"responsible_path":"/A.app"}"#
        );
    }

    #[test]
    fn the_real_runner_gives_up_on_a_child_that_hangs() {
        let runner = SystemProbeRunner {
            exe: Some("/bin/sleep".into()),
            args: vec!["5".to_string()],
            timeout: Duration::from_millis(300),
        };
        let start = std::time::Instant::now();
        let err = runner.run().unwrap_err();
        assert!(err.contains("no answer within"), "{err}");
        assert!(start.elapsed() < Duration::from_secs(3));
        let (report, logged) = {
            let logged = RefCell::new(Vec::new());
            let r = report_via(&runner, None, &|m| logged.borrow_mut().push(m.to_string()));
            (r, logged.into_inner())
        };
        assert_eq!(report.entries, all_unknown());
        assert_eq!(logged.len(), 1);
    }

    /// A runner that stays inside `run` until the test releases it, so a test
    /// decides when callers are waiting instead of racing a timer.
    struct Gated {
        started: std::sync::atomic::AtomicUsize,
        entered: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
        entered_tx: std::sync::mpsc::Sender<()>,
        release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
        release_tx: std::sync::mpsc::Sender<()>,
        panics: std::sync::atomic::AtomicBool,
        line: String,
    }
    impl Gated {
        fn new(line: &str) -> Gated {
            let (entered_tx, entered) = std::sync::mpsc::channel();
            let (release_tx, release) = std::sync::mpsc::channel();
            Gated {
                started: Default::default(),
                entered: entered.into(),
                entered_tx,
                release: release.into(),
                release_tx,
                panics: Default::default(),
                line: line.to_string(),
            }
        }
        fn started(&self) -> usize {
            self.started.load(std::sync::atomic::Ordering::SeqCst)
        }
        fn wait_until_running(&self) {
            self.entered.lock().unwrap().recv().unwrap();
        }
        fn release(&self) {
            self.release_tx.send(()).unwrap();
        }
    }
    impl ProbeRunner for Gated {
        fn run(&self) -> Result<String, String> {
            self.started
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.entered_tx.send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
            if self.panics.load(std::sync::atomic::Ordering::SeqCst) {
                panic!("the probe runner fell over");
            }
            Ok(self.line.clone())
        }
    }

    fn wait_for_waiters(prober: &Prober, n: usize) {
        let start = std::time::Instant::now();
        while prober.flight.lock().unwrap().waiting != n {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "waiters never arrived"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    const GATED_LINE: &str = r#"{"full_disk_access":"allowed","screen_recording":"not_allowed","accessibility":"not_asked","automation":"unknown"}"#;

    #[test]
    fn concurrent_requests_share_one_child() {
        let runner = Gated::new(GATED_LINE);
        let prober = Prober::new();
        let reports: Vec<_> = std::thread::scope(|s| {
            let leader = s.spawn(|| prober.report(&runner, None, &|_| {}));
            // The child is running and held; only now do the others ask.
            runner.wait_until_running();
            let others: Vec<_> = (0..7)
                .map(|_| s.spawn(|| prober.report(&runner, None, &|_| {})))
                .collect();
            wait_for_waiters(&prober, 7);
            runner.release();
            let mut all = vec![leader.join().unwrap()];
            all.extend(others.into_iter().map(|h| h.join().unwrap()));
            all
        });
        assert_eq!(runner.started(), 1);
        for r in &reports {
            assert_eq!(r.entries, reports[0].entries);
        }
        assert_eq!(reports[0].entries[0], ("full_disk_access", State::Allowed));
        // Nothing is kept past the run: the next request starts a new child.
        runner.release();
        prober.report(&runner, None, &|_| {});
        assert_eq!(runner.started(), 2);
    }

    #[test]
    fn a_runner_that_panics_fails_its_waiters_and_the_next_call_starts_afresh() {
        let runner = Gated::new(GATED_LINE);
        runner
            .panics
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let prober = Prober::new();
        std::thread::scope(|s| {
            let leader = s.spawn(|| prober.report(&runner, None, &|_| {}));
            runner.wait_until_running();
            let waiters: Vec<_> = (0..2)
                .map(|_| s.spawn(|| prober.report(&runner, None, &|_| {})))
                .collect();
            wait_for_waiters(&prober, 2);
            runner.release();
            assert!(leader.join().is_err(), "the leader's thread panicked");
            for w in waiters {
                assert_eq!(w.join().unwrap().entries, all_unknown());
            }
        });
        assert_eq!(runner.started(), 1);
        // Not stuck "running": the next call runs a new child and reads it.
        runner
            .panics
            .store(false, std::sync::atomic::Ordering::SeqCst);
        runner.release();
        let report = prober.report(&runner, None, &|_| {});
        assert_eq!(runner.started(), 2);
        assert_eq!(report.entries[0], ("full_disk_access", State::Allowed));
    }

    fn line(automation: &str) -> Result<String, String> {
        Ok(format!(
            r#"{{"full_disk_access":"allowed","screen_recording":"allowed","accessibility":"allowed","automation":"{automation}"}}"#
        ))
    }

    fn automation(prober: &Prober, runner: Result<String, String>) -> State {
        prober.report(&Runner(runner), None, &|_| {}).entries[3].1
    }

    #[test]
    fn automation_keeps_the_last_definite_answer_while_reads_are_unknown() {
        let p = Prober::new();
        assert_eq!(automation(&p, line("unknown")), State::Unknown);
        assert_eq!(automation(&p, line("allowed")), State::Allowed);
        assert_eq!(automation(&p, line("unknown")), State::Allowed);
        // A failed child is not a fresh read: nothing stale is reported.
        assert_eq!(automation(&p, Err("exit status 1".into())), State::Unknown);
        assert_eq!(automation(&p, line("unknown")), State::Allowed);
        // A new process starts with nothing.
        assert_eq!(automation(&Prober::new(), line("unknown")), State::Unknown);
    }

    #[test]
    fn a_fresh_not_asked_clears_what_automation_remembered() {
        let p = Prober::new();
        assert_eq!(automation(&p, line("allowed")), State::Allowed);
        assert_eq!(automation(&p, line("not_asked")), State::NotAsked);
        assert_eq!(automation(&p, line("unknown")), State::Unknown);
    }

    #[test]
    fn a_fresh_definite_answer_replaces_what_automation_remembered() {
        let p = Prober::new();
        assert_eq!(automation(&p, line("allowed")), State::Allowed);
        assert_eq!(automation(&p, line("not_allowed")), State::NotAllowed);
        assert_eq!(automation(&p, line("unknown")), State::NotAllowed);
    }

    #[test]
    fn states_use_the_swift_packages_names() {
        assert_eq!(wire_status(State::Allowed), "granted");
        assert_eq!(wire_status(State::NotAllowed), "denied");
        assert_eq!(wire_status(State::NotAsked), "not_determined");
        assert_eq!(wire_status(State::Unknown), "unknown");
    }

    #[test]
    fn json_is_the_helper_permission_report_shape() {
        let report = PermissionsReport {
            entries: vec![
                ("screen_recording", State::Allowed),
                ("automation", State::NotAsked),
            ],
            responsible_path: None,
        };
        assert_eq!(
            report.to_json(),
            r#"{"services":[{"service":"screen_recording","status":"granted"},{"service":"automation","status":"not_determined"}]}"#
        );
        let with_path = PermissionsReport {
            entries: vec![("full_disk_access", State::NotAllowed)],
            responsible_path: Some(r#"/Apps/My "Agent"\x.app"#.to_string()),
        };
        assert_eq!(
            with_path.to_json(),
            r#"{"services":[{"service":"full_disk_access","status":"denied"}],"responsible_path":"/Apps/My \"Agent\"\\x.app"}"#
        );
    }
}
