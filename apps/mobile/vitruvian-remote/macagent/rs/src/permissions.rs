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

use macos_permissions::{self as perms, Service, State};
use vitruvian_remote_macagent_metrics::json::{JsonObject, JsonValue};

use crate::http_util::{is_loopback_addr, HttpRequest, HttpResponse};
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
            ("automation", checks.automation(SYSTEM_EVENTS_BUNDLE_ID)),
            // No API reads Local Network, and the probe that could makes
            // macOS ask; the menu app says macOS asks on first use.
            ("local_network", State::Unknown),
        ],
        responsible_path: checks.responsible_path(),
    }
}

pub fn current_report() -> PermissionsReport {
    report_with(&LiveChecks)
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
