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

//! macOS privacy-permission status for a helper process written in Rust.
//!
//! The Rust half of `packages/macos-permissions`. A background helper (Vitruvian
//! Remote's agent, say) holds permissions of its own that the app showing them
//! can't read, so the helper checks them itself and serves a [`Report`]: the
//! same JSON the Swift package's `HelperPermissionReport` decodes,
//!
//! ```json
//! {"services":[{"service":"screen_recording","status":"granted"}],"responsible_path":"/…"}
//! ```
//!
//! Every check only looks; none can make macOS ask. A check that macOS can't
//! answer reads [`Status::Unknown`], never a guess. Off macOS every check reads
//! unknown, so code that uses the crate builds and tests on Linux too.
//!
//! A check answers for the process macOS holds responsible, which for a child
//! process is the app that started it, not the child: [`responsible_path`]
//! says which one that is.

use std::fmt::Write as _;

/// One permission's status, with the Swift package's `PermissionStatus` wire values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    Granted,
    Denied,
    /// macOS hasn't asked yet, or (for the yes/no checks) the answer is no.
    NotDetermined,
    /// It can't be checked from here.
    Unknown,
}

impl Status {
    /// The wire value: `granted`, `denied`, `not_determined` or `unknown`.
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Granted => "granted",
            Status::Denied => "denied",
            Status::NotDetermined => "not_determined",
            Status::Unknown => "unknown",
        }
    }

    /// Maps a `TCCAccessPreflight` result: 0 granted, 1 denied, 2 not asked
    /// yet, anything else unknown.
    pub fn from_preflight(value: i32) -> Self {
        match value {
            0 => Status::Granted,
            1 => Status::Denied,
            2 => Status::NotDetermined,
            _ => Status::Unknown,
        }
    }

    /// Maps an `AEDeterminePermissionToAutomateTarget` result: `noErr` granted,
    /// `errAEEventNotPermitted` denied, `errAEEventWouldRequireUserConsent` not
    /// asked yet. A target that isn't running (`procNotFound`) and any other
    /// error read as unknown.
    pub fn from_apple_event_result(result: i32) -> Self {
        match result {
            0 => Status::Granted,
            -1743 => Status::Denied,
            -1744 => Status::NotDetermined,
            _ => Status::Unknown,
        }
    }
}

/// The wire names of the permissions, the Swift `MacPermission` raw values.
pub mod service {
    pub const ACCESSIBILITY: &str = "accessibility";
    pub const SCREEN_RECORDING: &str = "screen_recording";
    pub const FULL_DISK_ACCESS: &str = "full_disk_access";
    pub const AUTOMATION: &str = "automation";
    pub const LOCAL_NETWORK: &str = "local_network";
}

/// The TCC service [`preflight`] reads for Full Disk Access.
pub const TCC_FULL_DISK_ACCESS: &str = "kTCCServiceSystemPolicyAllFiles";

/// The status of a TCC service such as [`TCC_FULL_DISK_ACCESS`], through the
/// private `TCCAccessPreflight`, loaded at run time. Never prompts.
///
/// Use it only for the file-access services (Full Disk Access, Desktop,
/// Documents, Downloads): macOS answers "denied" for a service it doesn't
/// track, such as Local Network. Unknown if the function can't be loaded.
pub fn preflight(service: &str) -> Status {
    sys::preflight(service)
}

/// The executable path of the process macOS holds responsible for this one:
/// the app whose name System Settings shows. `None` if it can't be found.
pub fn responsible_path() -> Option<String> {
    sys::responsible_path()
}

/// Screen Recording, through `CGPreflightScreenCaptureAccess`. macOS only
/// says yes or no, so no reads as not asked yet.
pub fn screen_recording() -> Status {
    sys::screen_recording()
}

/// Accessibility, through `AXIsProcessTrusted`. macOS only says yes or no, so
/// no reads as not asked yet.
pub fn accessibility() -> Status {
    sys::accessibility()
}

/// Whether this process may send Apple Events to the app with `bundle_id`,
/// through `AEDeterminePermissionToAutomateTarget` with asking turned off.
/// Unknown when that app isn't running. It can block for a moment, so don't
/// call it on a thread that must stay responsive.
pub fn automation(bundle_id: &str) -> Status {
    sys::automation(bundle_id)
}

/// What a helper serves: each permission's wire name and status, and the
/// process macOS holds responsible.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    pub entries: Vec<(String, Status)>,
    pub responsible_path: Option<String>,
}

impl Report {
    /// The JSON `HelperPermissionReport` decodes. `responsible_path` is left
    /// out when there is none.
    pub fn to_json(&self) -> String {
        let mut out = String::from(r#"{"services":["#);
        for (i, (service, status)) in self.entries.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(r#"{"service":"#);
            push_json_string(&mut out, service);
            out.push_str(r#","status":"#);
            push_json_string(&mut out, status.as_str());
            out.push('}');
        }
        out.push(']');
        if let Some(path) = &self.responsible_path {
            out.push_str(r#","responsible_path":"#);
            push_json_string(&mut out, path);
        }
        out.push('}');
        out
    }
}

fn push_json_string(out: &mut String, value: &str) {
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(target_os = "macos")]
mod sys {
    use super::Status;
    use std::ffi::{c_char, c_int, c_void};
    use std::ptr;
    use std::sync::OnceLock;

    type CFStringRef = *const c_void;
    type PreflightFn = unsafe extern "C" fn(CFStringRef, *const c_void) -> c_int;
    type ResponsibleFn = unsafe extern "C" fn(c_int) -> c_int;

    const RTLD_NOW: c_int = 0x2;
    // Darwin's RTLD_DEFAULT is ((void *)-2).
    const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    // PROC_PIDPATHINFO_MAXSIZE, 4 * MAXPATHLEN.
    const PROC_PIDPATH_MAX: usize = 4096;
    // Four-character codes from AEDataModel.h.
    const TYPE_NULL: u32 = u32::from_be_bytes(*b"null");
    const TYPE_WILD_CARD: u32 = u32::from_be_bytes(*b"****");
    const TYPE_APPLICATION_BUNDLE_ID: u32 = u32::from_be_bytes(*b"bund");

    // AEDataModel.h wraps its types in `#pragma pack(push, 2)`.
    #[repr(C, packed(2))]
    struct AEDesc {
        descriptor_type: u32,
        data_handle: *mut c_void,
    }

    // libSystem.
    extern "C" {
        fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn getpid() -> c_int;
        fn proc_pidpath(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringCreateWithBytes(
            alloc: *const c_void,
            bytes: *const u8,
            num_bytes: isize,
            encoding: u32,
            is_external_representation: u8,
        ) -> CFStringRef;
        fn CFRelease(cf: *const c_void);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        // Returns Boolean, an unsigned char.
        fn AXIsProcessTrusted() -> u8;
    }

    #[link(name = "CoreServices", kind = "framework")]
    extern "C" {
        fn AECreateDesc(
            type_code: u32,
            data_ptr: *const c_void,
            data_size: isize,
            result: *mut AEDesc,
        ) -> i16;
        fn AEDisposeDesc(desc: *mut AEDesc) -> i16;
        fn AEDeterminePermissionToAutomateTarget(
            target: *const AEDesc,
            event_class: u32,
            event_id: u32,
            ask_user_if_needed: u8,
        ) -> i32;
    }

    fn preflight_fn() -> Option<PreflightFn> {
        static PREFLIGHT: OnceLock<Option<PreflightFn>> = OnceLock::new();
        *PREFLIGHT.get_or_init(|| unsafe {
            let handle = dlopen(
                b"/System/Library/PrivateFrameworks/TCC.framework/TCC\0"
                    .as_ptr()
                    .cast(),
                RTLD_NOW,
            );
            if handle.is_null() {
                return None;
            }
            let symbol = dlsym(handle, b"TCCAccessPreflight\0".as_ptr().cast());
            if symbol.is_null() {
                return None;
            }
            Some(std::mem::transmute::<*mut c_void, PreflightFn>(symbol))
        })
    }

    fn responsible_fn() -> Option<ResponsibleFn> {
        static RESPONSIBLE: OnceLock<Option<ResponsibleFn>> = OnceLock::new();
        *RESPONSIBLE.get_or_init(|| unsafe {
            let symbol = dlsym(
                RTLD_DEFAULT,
                b"responsibility_get_pid_responsible_for_pid\0"
                    .as_ptr()
                    .cast(),
            );
            if symbol.is_null() {
                return None;
            }
            Some(std::mem::transmute::<*mut c_void, ResponsibleFn>(symbol))
        })
    }

    pub fn preflight(service: &str) -> Status {
        let Some(preflight) = preflight_fn() else {
            return Status::Unknown;
        };
        unsafe {
            let name = CFStringCreateWithBytes(
                ptr::null(),
                service.as_ptr(),
                service.len() as isize,
                K_CF_STRING_ENCODING_UTF8,
                0,
            );
            if name.is_null() {
                return Status::Unknown;
            }
            let value = preflight(name, ptr::null());
            CFRelease(name);
            Status::from_preflight(value)
        }
    }

    pub fn responsible_path() -> Option<String> {
        let responsible = responsible_fn()?;
        let pid = unsafe { responsible(getpid()) };
        if pid <= 0 {
            return None;
        }
        let mut buffer = vec![0u8; PROC_PIDPATH_MAX];
        let length = unsafe { proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
        if length <= 0 {
            return None;
        }
        buffer.truncate(length as usize);
        Some(String::from_utf8_lossy(&buffer).into_owned())
    }

    pub fn screen_recording() -> Status {
        if unsafe { CGPreflightScreenCaptureAccess() } {
            Status::Granted
        } else {
            Status::NotDetermined
        }
    }

    pub fn accessibility() -> Status {
        if unsafe { AXIsProcessTrusted() } != 0 {
            Status::Granted
        } else {
            Status::NotDetermined
        }
    }

    pub fn automation(bundle_id: &str) -> Status {
        let mut target = AEDesc {
            descriptor_type: TYPE_NULL,
            data_handle: ptr::null_mut(),
        };
        unsafe {
            let created = AECreateDesc(
                TYPE_APPLICATION_BUNDLE_ID,
                bundle_id.as_ptr().cast(),
                bundle_id.len() as isize,
                &mut target,
            );
            if created != 0 {
                return Status::Unknown;
            }
            // Asking is off (the last argument), so this never prompts.
            let result =
                AEDeterminePermissionToAutomateTarget(&target, TYPE_WILD_CARD, TYPE_WILD_CARD, 0);
            AEDisposeDesc(&mut target);
            Status::from_apple_event_result(result)
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod sys {
    use super::Status;

    pub fn preflight(_service: &str) -> Status {
        Status::Unknown
    }

    pub fn responsible_path() -> Option<String> {
        None
    }

    pub fn screen_recording() -> Status {
        Status::Unknown
    }

    pub fn accessibility() -> Status {
        Status::Unknown
    }

    pub fn automation(_bundle_id: &str) -> Status {
        Status::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_strings_match_the_swift_package() {
        assert_eq!(Status::Granted.as_str(), "granted");
        assert_eq!(Status::Denied.as_str(), "denied");
        assert_eq!(Status::NotDetermined.as_str(), "not_determined");
        assert_eq!(Status::Unknown.as_str(), "unknown");
    }

    #[test]
    fn preflight_values_map_like_the_swift_package() {
        assert_eq!(Status::from_preflight(0), Status::Granted);
        assert_eq!(Status::from_preflight(1), Status::Denied);
        assert_eq!(Status::from_preflight(2), Status::NotDetermined);
        assert_eq!(Status::from_preflight(7), Status::Unknown);
        assert_eq!(Status::from_preflight(-1), Status::Unknown);
    }

    #[test]
    fn apple_event_results_map_like_the_swift_package() {
        assert_eq!(Status::from_apple_event_result(0), Status::Granted);
        assert_eq!(Status::from_apple_event_result(-1743), Status::Denied);
        assert_eq!(
            Status::from_apple_event_result(-1744),
            Status::NotDetermined
        );
        // procNotFound: the target isn't running, so there is nothing to ask.
        assert_eq!(Status::from_apple_event_result(-600), Status::Unknown);
        assert_eq!(Status::from_apple_event_result(-50), Status::Unknown);
    }

    fn two_entries() -> Vec<(String, Status)> {
        vec![
            ("screen_recording".to_string(), Status::Granted),
            ("automation".to_string(), Status::NotDetermined),
        ]
    }

    #[test]
    fn report_json_without_a_responsible_path_leaves_the_key_out() {
        let report = Report {
            entries: two_entries(),
            responsible_path: None,
        };
        assert_eq!(
            report.to_json(),
            r#"{"services":[{"service":"screen_recording","status":"granted"},{"service":"automation","status":"not_determined"}]}"#
        );
    }

    #[test]
    fn report_json_escapes_quotes_and_backslashes_in_the_path() {
        let report = Report {
            entries: two_entries(),
            responsible_path: Some(r#"/Apps/My "Agent"\x.app"#.to_string()),
        };
        assert_eq!(
            report.to_json(),
            r#"{"services":[{"service":"screen_recording","status":"granted"},{"service":"automation","status":"not_determined"}],"responsible_path":"/Apps/My \"Agent\"\\x.app"}"#
        );
    }

    #[test]
    fn report_json_escapes_control_characters() {
        let report = Report {
            entries: vec![],
            responsible_path: Some("a\nb\tc\u{1}".to_string()),
        };
        assert_eq!(
            report.to_json(),
            r#"{"services":[],"responsible_path":"a\nb\tc\u0001"}"#
        );
    }

    #[test]
    fn an_unknown_tcc_service_is_never_granted() {
        // macOS answers "denied" for a service it doesn't track; elsewhere it
        // can't be checked. Neither may read as granted.
        assert_ne!(preflight("kTCCServiceBogusForTest"), Status::Granted);
    }

    #[test]
    fn automating_an_app_that_cannot_be_running_reads_unknown() {
        // No such app, so it isn't running: macOS answers procNotFound.
        assert_eq!(
            automation("dev.vitruvian.macos-permissions.no-such-app"),
            Status::Unknown
        );
    }

    #[test]
    fn yes_no_checks_never_claim_denied() {
        // macOS only says yes or no for these, and no reads as not asked yet,
        // like the Swift package. Off macOS they can't be checked.
        for status in [screen_recording(), accessibility()] {
            if cfg!(target_os = "macos") {
                assert!(
                    matches!(status, Status::Granted | Status::NotDetermined),
                    "{status:?}"
                );
            } else {
                assert_eq!(status, Status::Unknown);
            }
        }
    }

    #[test]
    fn responsible_path_is_an_absolute_path_on_macos() {
        let path = responsible_path();
        if cfg!(target_os = "macos") {
            let path = path.expect("macOS names a responsible process");
            assert!(path.starts_with('/'), "{path}");
        } else {
            assert_eq!(path, None);
        }
    }
}
