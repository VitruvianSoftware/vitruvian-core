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

/// This executable with [`PROBE_FLAG`], as a child (so macOS still decides
/// for this app), killed after [`PROBE_TIMEOUT`].
pub struct SystemProbeRunner;

impl ProbeRunner for SystemProbeRunner {
    fn run(&self) -> Result<String, String> {
        let exe = std::env::current_exe().map_err(|e| format!("no path to itself: {e}"))?;
        let exe = exe.to_string_lossy().into_owned();
        let (stdout, _stderr, err) =
            crate::sampler::run_tool_within(PROBE_TIMEOUT, &exe, &[PROBE_FLAG.to_string()], None);
        match err {
            None => Ok(stdout),
            Some(why) => Err(why),
        }
    }
}

/// The report built from one run of `runner`. If the child fails, times out
/// or prints something unreadable, every service reads unknown and one line
/// is logged. The responsible path is read here: it does not go stale.
pub fn report_via(
    runner: &dyn ProbeRunner,
    responsible_path: Option<String>,
    log: &dyn Fn(&str),
) -> PermissionsReport {
    let probed = match runner.run() {
        Ok(text) => parse_probe_line(&text).or_else(|| {
            log("permission check: the check printed something unreadable");
            None
        }),
        Err(why) => {
            log(&format!("permission check failed: {why}"));
            None
        }
    };
    let mut entries: Vec<(&'static str, State)> = match probed {
        Some(entries) => entries,
        None => PROBED.iter().map(|n| (*n, State::Unknown)).collect(),
    };
    entries.push(("local_network", State::Unknown));
    PermissionsReport {
        entries,
        responsible_path,
    }
}

pub fn current_report() -> PermissionsReport {
    let responsible = LiveChecks.responsible_path();
    report_via(&SystemProbeRunner, responsible, &|m| log_line(m))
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
    fn a_real_child_that_hangs_is_killed_at_the_time_limit() {
        // The real runner's timeout path, through the same helper, with a
        // stand-in for the agent that never answers.
        let start = std::time::Instant::now();
        let (_, _, err) = crate::sampler::run_tool_within(
            Duration::from_millis(200),
            "/bin/sleep",
            &["5".to_string()],
            None,
        );
        assert!(err.unwrap().contains("no answer within"));
        assert!(start.elapsed() < Duration::from_secs(3));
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
