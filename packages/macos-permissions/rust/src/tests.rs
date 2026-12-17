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

//! What the crate maps by itself, on any platform: TCC and Apple Event
//! answers to a [`State`], and [`Report`]'s JSON. The macOS calls get one
//! smoke test, on a Mac only.

use std::collections::BTreeMap;

use serde_json::json;

use crate::*;

#[test]
fn preflight_codes() {
    assert_eq!(state_from_preflight_code(Some(0)), State::Allowed);
    assert_eq!(state_from_preflight_code(Some(1)), State::NotAllowed);
    assert_eq!(state_from_preflight_code(Some(2)), State::NotAsked);
    assert_eq!(state_from_preflight_code(Some(7)), State::Unknown);
    assert_eq!(state_from_preflight_code(Some(-1)), State::Unknown);
    assert_eq!(state_from_preflight_code(None), State::Unknown);
}

#[test]
fn ae_codes() {
    assert_eq!(state_from_ae_code(0), State::Allowed);
    assert_eq!(state_from_ae_code(-1743), State::NotAllowed);
    assert_eq!(state_from_ae_code(-1744), State::NotAsked);
    // System Events not running.
    assert_eq!(state_from_ae_code(-600), State::Unknown);
    assert_eq!(AE_TARGET_NOT_RUNNING, -600);
    assert_eq!(state_from_ae_code(1), State::Unknown);
}

#[test]
fn trusted_is_allowed_and_untrusted_is_never_a_no() {
    // The older yes/no checks cannot tell "not allowed" from "not asked".
    assert_eq!(state_from_trusted(true), State::Allowed);
    assert_eq!(state_from_trusted(false), State::Unknown);
}

#[test]
fn fallback_only_when_tcc_gives_no_answer() {
    let never = || -> Option<bool> { panic!("the fallback ran with an answer in hand") };
    assert_eq!(code_or_fallback(Some(1), never), Some(1));
    assert_eq!(code_or_fallback(Some(7), never), Some(7));
    assert_eq!(code_or_fallback(None, || Some(true)), Some(0));
    assert_eq!(code_or_fallback(None, || Some(false)), None);
    assert_eq!(code_or_fallback(None, || None), None);
}

#[test]
fn tcc_names() {
    let names: Vec<_> = Service::ALL.iter().map(|s| s.tcc_name()).collect();
    assert_eq!(
        names,
        [
            "kTCCServiceSystemPolicyAllFiles",
            "kTCCServiceSystemPolicyDesktopFolder",
            "kTCCServiceSystemPolicyDocumentsFolder",
            "kTCCServiceSystemPolicyDownloadsFolder",
            "kTCCServiceAccessibility",
            "kTCCServiceScreenCapture",
            "kTCCServiceMicrophone",
            "kTCCServiceCamera",
        ]
    );
    for s in Service::ALL {
        assert_eq!(Service::from_tcc_name(s.tcc_name()), Some(s));
    }
    assert_eq!(Service::from_tcc_name("kTCCServiceNope"), None);
}

#[test]
fn state_keys_round_trip() {
    for (s, k) in [
        (State::Allowed, "allowed"),
        (State::NotAllowed, "not_allowed"),
        (State::NotAsked, "not_asked"),
        (State::Unknown, "unknown"),
    ] {
        assert_eq!(s.key(), k);
        assert_eq!(State::parse(k), s);
    }
    assert_eq!(State::parse("Allowed"), State::Unknown);
    assert_eq!(State::parse(""), State::Unknown);
}

#[test]
fn report_json_round_trip() {
    let r = Report {
        checked_at: 1_700_000_000,
        responsible: Some("/Applications/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay".into()),
        items: BTreeMap::from([
            ("desktop".to_string(), State::Allowed),
            ("documents".to_string(), State::NotAsked),
            ("screen_recording".to_string(), State::Unknown),
        ]),
    };
    let v = r.to_json();
    assert_eq!(
        v,
        json!({
            "checked_at": 1_700_000_000u64,
            "responsible": "/Applications/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay",
            "items": {"desktop": "allowed", "documents": "not_asked", "screen_recording": "unknown"},
        })
    );
    assert_eq!(Report::from_json(&v), Some(r));
    let none = Report {
        checked_at: 5,
        responsible: None,
        items: BTreeMap::new(),
    };
    assert_eq!(none.to_json()["responsible"], serde_json::Value::Null);
    assert_eq!(Report::from_json(&none.to_json()), Some(none));
}

#[test]
fn report_from_json_is_strict_about_its_frame_and_lenient_about_states() {
    assert_eq!(Report::from_json(&json!(null)), None);
    assert_eq!(Report::from_json(&json!({"items": {}})), None);
    assert_eq!(
        Report::from_json(&json!({"checked_at": "1", "items": {}})),
        None
    );
    assert_eq!(Report::from_json(&json!({"checked_at": 1})), None);
    // A state this version does not know is unknown; a value that is not a
    // string is left out.
    let r = Report::from_json(&json!({
        "checked_at": 1,
        "items": {"desktop": "maybe", "camera": 3}
    }))
    .unwrap();
    assert_eq!(r.responsible, None);
    assert_eq!(
        r.items,
        BTreeMap::from([("desktop".to_string(), State::Unknown)])
    );
}

/// Off a Mac every call is a shrug, never a guess.
#[cfg(not(target_os = "macos"))]
#[test]
fn elsewhere_everything_is_unknown() {
    for s in Service::ALL {
        assert_eq!(preflight(s), State::Unknown);
        assert_eq!(preflight_code(s.tcc_name()), None);
    }
    assert_eq!(automation("com.apple.systemevents"), State::Unknown);
    assert_eq!(automation_code("com.apple.systemevents"), None);
    assert_eq!(request_automation("com.apple.systemevents"), State::Unknown);
    assert_eq!(request_accessibility(), State::Unknown);
    assert_eq!(request_screen_capture(), State::Unknown);
    assert_eq!(responsible_path(), None);
}

/// The real calls, read-only (nothing here can open a dialog): they answer
/// without crashing, and this test process has a responsible app on disk.
#[cfg(target_os = "macos")]
#[test]
fn the_real_calls_answer() {
    for s in Service::ALL {
        let _ = preflight(s);
    }
    let _ = automation("com.apple.systemevents");
    // A bundle id with a NUL in it cannot be passed on: unknown, not a crash.
    assert_eq!(automation("bad\0id"), State::Unknown);
    assert_eq!(automation_code("bad\0id"), None);
    // (The code and the state are one answer: `automation` is
    // `state_from_ae_code` of it, which `ae_codes` covers; two live calls
    // would only measure whether System Events moved in between.)
    let p = responsible_path().expect("a responsible process");
    assert!(p.is_absolute(), "{}", p.display());
}

#[test]
fn full_disk_access_covers_folder_services() {
    for service in [
        Service::DesktopFolder,
        Service::DocumentsFolder,
        Service::DownloadsFolder,
    ] {
        assert!(service.is_covered_by_full_disk_access());
        // Already granted directly: no need to fall back to Full Disk Access.
        assert_eq!(
            folder_code_with_full_disk_access(Some(service), Some(0), || panic!(
                "should not check FDA"
            )),
            Some(0)
        );
        // Not asked, denied, or unknown directly: Full Disk Access covers it.
        for direct in [Some(2), Some(1), None] {
            assert_eq!(
                folder_code_with_full_disk_access(Some(service), direct, || Some(0)),
                Some(0)
            );
            assert_eq!(
                folder_code_with_full_disk_access(Some(service), direct, || Some(1)),
                direct
            );
            assert_eq!(
                folder_code_with_full_disk_access(Some(service), direct, || None),
                direct
            );
        }
    }

    for service in [
        Service::FullDiskAccess,
        Service::Accessibility,
        Service::ScreenCapture,
        Service::Microphone,
        Service::Camera,
    ] {
        assert!(!service.is_covered_by_full_disk_access());
        assert_eq!(
            folder_code_with_full_disk_access(Some(service), Some(2), || panic!(
                "should not check FDA"
            )),
            Some(2)
        );
    }

    assert_eq!(
        folder_code_with_full_disk_access(None, Some(2), || panic!("should not check FDA")),
        Some(2)
    );
}
