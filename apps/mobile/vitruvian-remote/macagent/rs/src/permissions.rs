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
//! its own and serves them in the JSON the `MacPermissions` package's
//! `HelperPermissionReport` decodes. Every check only looks; reading this
//! never makes macOS ask. Answered to this Mac only (loopback), with no token:
//! it says which permissions the agent holds, which is nobody else's business.

use macos_permissions::{self as perms, service, Report, Status};

use crate::http_util::{is_loopback_addr, HttpRequest, HttpResponse};
use crate::mcp::is_loopback_host;

/// The app the agent scripts for key presses (presenter mode, input
/// commands). Its Automation row reads unknown while it isn't running.
pub const SYSTEM_EVENTS_BUNDLE_ID: &str = "com.apple.systemevents";

/// The checks behind the report, so a test can stand in for macOS.
pub trait Checks {
    fn preflight(&self, tcc_service: &str) -> Status;
    fn screen_recording(&self) -> Status;
    fn accessibility(&self) -> Status;
    fn automation(&self, bundle_id: &str) -> Status;
    fn responsible_path(&self) -> Option<String>;
}

/// macOS itself, through `//packages/macos-permissions/rust`.
pub struct LiveChecks;

impl Checks for LiveChecks {
    fn preflight(&self, tcc_service: &str) -> Status {
        perms::preflight(tcc_service)
    }
    fn screen_recording(&self) -> Status {
        perms::screen_recording()
    }
    fn accessibility(&self) -> Status {
        perms::accessibility()
    }
    fn automation(&self, bundle_id: &str) -> Status {
        perms::automation(bundle_id)
    }
    fn responsible_path(&self) -> Option<String> {
        perms::responsible_path()
    }
}

/// The five permissions the agent uses, in the order the menu app lists them.
pub fn report_with(checks: &dyn Checks) -> Report {
    Report {
        entries: vec![
            (
                service::FULL_DISK_ACCESS.to_string(),
                checks.preflight(perms::TCC_FULL_DISK_ACCESS),
            ),
            (
                service::SCREEN_RECORDING.to_string(),
                checks.screen_recording(),
            ),
            (service::ACCESSIBILITY.to_string(), checks.accessibility()),
            (
                service::AUTOMATION.to_string(),
                checks.automation(SYSTEM_EVENTS_BUNDLE_ID),
            ),
            // No API reads Local Network, and the probe that could makes
            // macOS ask; the menu app says macOS asks on first use.
            (service::LOCAL_NETWORK.to_string(), Status::Unknown),
        ],
        responsible_path: checks.responsible_path(),
    }
}

pub fn current_report() -> Report {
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
        preflighted: RefCell<Vec<String>>,
        automated: RefCell<Vec<String>>,
    }

    impl Checks for FakeChecks {
        fn preflight(&self, tcc_service: &str) -> Status {
            self.preflighted.borrow_mut().push(tcc_service.to_string());
            Status::Denied
        }
        fn screen_recording(&self) -> Status {
            Status::Granted
        }
        fn accessibility(&self) -> Status {
            Status::NotDetermined
        }
        fn automation(&self, bundle_id: &str) -> Status {
            self.automated.borrow_mut().push(bundle_id.to_string());
            Status::Unknown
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
                ("full_disk_access".to_string(), Status::Denied),
                ("screen_recording".to_string(), Status::Granted),
                ("accessibility".to_string(), Status::NotDetermined),
                ("automation".to_string(), Status::Unknown),
                ("local_network".to_string(), Status::Unknown),
            ]
        );
        assert_eq!(
            report.responsible_path.as_deref(),
            Some("/Agent.app/Contents/MacOS/vitruvian-remote-agent")
        );
        // TCCAccessPreflight answers "denied" for services it doesn't track,
        // so it is asked about Full Disk Access only.
        assert_eq!(
            *fake.preflighted.borrow(),
            vec!["kTCCServiceSystemPolicyAllFiles".to_string()]
        );
        assert_eq!(
            *fake.automated.borrow(),
            vec!["com.apple.systemevents".to_string()]
        );
    }
}
