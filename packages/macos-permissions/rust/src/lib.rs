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

//! What macOS's privacy settings (TCC) say about this process, read without
//! opening a dialog, and the few calls that do ask.
//!
//! macOS decides each permission for the *responsible* program: the app that
//! started this process, or this process itself when launchd started it.
//! [`responsible_path`] says which one that is, so a report can name it.
//!
//! On other platforms every read is [`State::Unknown`] and
//! [`responsible_path`] is `None`, so code that uses this crate builds and
//! tests anywhere.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{json, Value};

#[cfg(target_os = "macos")]
mod macos;

/// A permission TCC can be asked about with a preflight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Service {
    FullDiskAccess,
    DesktopFolder,
    DocumentsFolder,
    DownloadsFolder,
    Accessibility,
    ScreenCapture,
    Microphone,
    Camera,
}

impl Service {
    pub const ALL: [Service; 8] = [
        Service::FullDiskAccess,
        Service::DesktopFolder,
        Service::DocumentsFolder,
        Service::DownloadsFolder,
        Service::Accessibility,
        Service::ScreenCapture,
        Service::Microphone,
        Service::Camera,
    ];

    /// TCC's own name for it.
    pub fn tcc_name(self) -> &'static str {
        match self {
            Service::FullDiskAccess => "kTCCServiceSystemPolicyAllFiles",
            Service::DesktopFolder => "kTCCServiceSystemPolicyDesktopFolder",
            Service::DocumentsFolder => "kTCCServiceSystemPolicyDocumentsFolder",
            Service::DownloadsFolder => "kTCCServiceSystemPolicyDownloadsFolder",
            Service::Accessibility => "kTCCServiceAccessibility",
            Service::ScreenCapture => "kTCCServiceScreenCapture",
            Service::Microphone => "kTCCServiceMicrophone",
            Service::Camera => "kTCCServiceCamera",
        }
    }

    /// The service TCC calls `name`, if it is one of these.
    pub fn from_tcc_name(name: &str) -> Option<Service> {
        Service::ALL.into_iter().find(|s| s.tcc_name() == name)
    }

    /// Whether macOS Full Disk Access already grants access to this service,
    /// so macOS never prompts separately and its own TCC entry stays unset.
    pub fn is_covered_by_full_disk_access(self) -> bool {
        matches!(
            self,
            Service::DesktopFolder | Service::DocumentsFolder | Service::DownloadsFolder
        )
    }
}

/// What macOS says about one permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    Allowed,
    /// Asked, and the answer was no (or it was switched off later).
    NotAllowed,
    /// Never asked: the first use opens macOS's dialog.
    NotAsked,
    /// macOS did not say. Never reported as a yes or a no.
    Unknown,
}

impl State {
    /// The string in JSON: `allowed`, `not_allowed`, `not_asked`, `unknown`.
    pub fn key(self) -> &'static str {
        match self {
            State::Allowed => "allowed",
            State::NotAllowed => "not_allowed",
            State::NotAsked => "not_asked",
            State::Unknown => "unknown",
        }
    }

    /// The reverse of [`State::key`]; anything else is `Unknown`.
    pub fn parse(s: &str) -> State {
        match s {
            "allowed" => State::Allowed,
            "not_allowed" => State::NotAllowed,
            "not_asked" => State::NotAsked,
            _ => State::Unknown,
        }
    }
}

/// `TCCAccessPreflight`'s answer: 0 allowed, 1 not allowed, 2 not asked.
/// Anything else, or no answer (the call could not be made), is unknown.
pub fn state_from_preflight_code(code: Option<i32>) -> State {
    match code {
        Some(0) => State::Allowed,
        Some(1) => State::NotAllowed,
        Some(2) => State::NotAsked,
        _ => State::Unknown,
    }
}

/// `AEDeterminePermissionToAutomateTarget`'s answer: 0 allowed, -1743
/// (`errAEEventNotPermitted`) not allowed, -1744
/// (`errAEEventWouldRequireUserConsent`) not asked. Anything else, such as
/// -600 when the target app is not running, is unknown.
pub fn state_from_ae_code(code: i32) -> State {
    match code {
        0 => State::Allowed,
        -1743 => State::NotAllowed,
        -1744 => State::NotAsked,
        _ => State::Unknown,
    }
}

/// The older yes/no checks (`AXIsProcessTrusted` and friends): a yes is
/// allowed, but a no cannot tell "not allowed" from "not asked", so it is
/// unknown.
pub fn state_from_trusted(trusted: bool) -> State {
    if trusted {
        State::Allowed
    } else {
        State::Unknown
    }
}

/// TCC's code when it gave one; otherwise the older check, where there is
/// one, as code 0 on a yes. A no from it stays no answer (see
/// [`state_from_trusted`]).
pub fn code_or_fallback(code: Option<i32>, fallback: impl FnOnce() -> Option<bool>) -> Option<i32> {
    match code {
        Some(c) => Some(c),
        None => fallback()?.then_some(0),
    }
}

/// For folder services already covered by Full Disk Access, return `Some(0)`
/// when the direct folder check is not `Some(0)` and `full_disk_access()` is
/// `Some(0)`. Non-folder services never call `full_disk_access`.
pub fn folder_code_with_full_disk_access(
    service: Option<Service>,
    direct: Option<i32>,
    full_disk_access: impl FnOnce() -> Option<i32>,
) -> Option<i32> {
    if direct == Some(0) {
        return direct;
    }
    if service.is_some_and(Service::is_covered_by_full_disk_access) && full_disk_access() == Some(0)
    {
        return Some(0);
    }
    direct
}

/// The raw preflight code for the TCC service called `tcc_name`, with no
/// dialog. For Accessibility and Screen Recording, when TCC gives no answer,
/// the older checks stand in (`AXIsProcessTrusted`,
/// `CGPreflightScreenCaptureAccess`): 0 on a yes, `None` on a no. For
/// folder services, Full Disk Access (`kTCCServiceSystemPolicyAllFiles`) counts
/// as allowed (0) when the folder's own TCC entry has not been set. `None`
/// whenever the call cannot be made, and always off a Mac.
pub fn preflight_code(tcc_name: &str) -> Option<i32> {
    #[cfg(target_os = "macos")]
    {
        let service = Service::from_tcc_name(tcc_name);
        let direct = code_or_fallback(macos::tcc_preflight(tcc_name), || match service? {
            Service::Accessibility => Some(macos::ax_trusted()),
            Service::ScreenCapture => Some(macos::screen_capture_preflight()),
            _ => None,
        });
        folder_code_with_full_disk_access(service, direct, || {
            macos::tcc_preflight(Service::FullDiskAccess.tcc_name())
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = tcc_name;
        None
    }
}

/// What TCC says about `service` for this process, with no dialog.
pub fn preflight(service: Service) -> State {
    state_from_preflight_code(preflight_code(service.tcc_name()))
}

/// Whether this process may send Apple Events to the app with this bundle
/// id (Automation), with no dialog. The target usually has to be running to
/// get an answer.
pub fn automation(target_bundle_id: &str) -> State {
    automation_with(target_bundle_id, false)
}

/// As [`automation`], but macOS shows its dialog if it has never asked.
/// Blocks until it is answered.
pub fn request_automation(target_bundle_id: &str) -> State {
    automation_with(target_bundle_id, true)
}

/// `AEDeterminePermissionToAutomateTarget`'s code when the target app is not
/// running (`procNotFound`): there is no answer, which is not a "no".
pub const AE_TARGET_NOT_RUNNING: i32 = -600;

/// The raw code behind [`automation`], with no dialog: 0, -1743, -1744,
/// [`AE_TARGET_NOT_RUNNING`], or another error. `None` when the call cannot
/// be made, and always off a Mac.
pub fn automation_code(target_bundle_id: &str) -> Option<i32> {
    #[cfg(target_os = "macos")]
    {
        macos::ae_permission(target_bundle_id, false)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = target_bundle_id;
        None
    }
}

fn automation_with(target_bundle_id: &str, ask: bool) -> State {
    #[cfg(target_os = "macos")]
    {
        macos::ae_permission(target_bundle_id, ask).map_or(State::Unknown, state_from_ae_code)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (target_bundle_id, ask);
        State::Unknown
    }
}

/// Asks for Accessibility: macOS shows its prompt pointing at System
/// Settings if this process is not trusted yet. Allowed if it already is,
/// otherwise unknown (the answer comes later, in System Settings).
pub fn request_accessibility() -> State {
    #[cfg(target_os = "macos")]
    {
        state_from_trusted(macos::ax_trusted_prompting())
    }
    #[cfg(not(target_os = "macos"))]
    {
        State::Unknown
    }
}

/// Asks for Screen Recording (`CGRequestScreenCaptureAccess`): allowed if it
/// already is, otherwise unknown.
pub fn request_screen_capture() -> State {
    #[cfg(target_os = "macos")]
    {
        state_from_trusted(macos::screen_capture_request())
    }
    #[cfg(not(target_os = "macos"))]
    {
        State::Unknown
    }
}

/// The program macOS holds responsible for this process (what TCC decides
/// for), as a path on disk. `None` if it cannot tell, and always off a Mac.
pub fn responsible_path() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        macos::responsible_path()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// One reading of several permissions, for a status file:
/// `{"checked_at": N, "responsible": "/path" | null, "items": {"<key>": "<state>", …}}`.
/// The keys are the caller's own names for what it checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Seconds since the epoch.
    pub checked_at: u64,
    /// [`responsible_path`] at the time.
    pub responsible: Option<String>,
    pub items: BTreeMap<String, State>,
}

impl Report {
    pub fn to_json(&self) -> Value {
        let items: serde_json::Map<String, Value> = self
            .items
            .iter()
            .map(|(k, s)| (k.clone(), json!(s.key())))
            .collect();
        json!({
            "checked_at": self.checked_at,
            "responsible": self.responsible,
            "items": items,
        })
    }

    /// `None` unless `checked_at` is a number and `items` an object. A state
    /// string this version does not know reads as unknown; an item whose
    /// value is not a string is left out.
    pub fn from_json(v: &Value) -> Option<Report> {
        let checked_at = v.get("checked_at")?.as_u64()?;
        let items = v
            .get("items")?
            .as_object()?
            .iter()
            .filter_map(|(k, s)| Some((k.clone(), State::parse(s.as_str()?))))
            .collect();
        let responsible = v
            .get("responsible")
            .and_then(Value::as_str)
            .map(str::to_string);
        Some(Report {
            checked_at,
            responsible,
            items,
        })
    }
}

#[cfg(test)]
mod tests;
