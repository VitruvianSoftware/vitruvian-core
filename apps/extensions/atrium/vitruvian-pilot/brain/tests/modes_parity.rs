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

//! What each mode lets a line do, against Freefall's Python
//! (`fixtures/modes.json`, written by `fixtures/record_modes.py` from the
//! pinned Python brain): for `press` lines on three platforms, whether
//! Background refuses them and whether Private Drive does; the Windows Drive
//! limit on one `type` line, counted in characters, in every mode and
//! platform; and which client refusals a planner may work around in which
//! modes.

use std::path::PathBuf;

use freefall_lines::{Command, Parsed, parse_line};
use pilot_brain::modes::{
    DRIVE_HINTS, DRIVE_RECOVERABLE, error_code, global_shortcut, global_shortcut_held,
    not_installed, private_drive_shortcut, private_drive_shortcut_held, recoverable, type_too_long,
};
use pilot_brain::prompt::Platform;
use serde_json::Value;

fn fixture() -> Value {
    let path = PathBuf::from(std::env::var("MODES").expect("MODES points at the fixture"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn platform(name: &str) -> Platform {
    match name {
        "macos" => Platform::Macos,
        "windows" => Platform::Windows,
        "linux" => Platform::Linux,
        other => panic!("{other}"),
    }
}

fn line(text: &str) -> Command {
    match parse_line(text, Some(100), Some(100), 0, None, false) {
        Some(Parsed::Command(c)) => c,
        other => panic!("{text:.40}: {other:?}"),
    }
}

#[test]
fn shortcuts_are_refused_as_python_refuses_them() {
    let f = fixture();
    let cases = f["shortcuts"].as_array().unwrap();
    assert!(cases.len() >= 1100, "{} cases", cases.len());
    let mut failures = vec![];
    for c in cases {
        let (text, p) = (
            c["line"].as_str().unwrap(),
            platform(c["platform"].as_str().unwrap()),
        );
        let cmd = line(text);
        let got = (global_shortcut(&cmd, p), private_drive_shortcut(&cmd, p));
        let want = (
            c["global"].as_bool().unwrap(),
            c["private_drive"].as_bool().unwrap(),
        );
        if got != want {
            failures.push(format!("{text} on {p:?}: rust {got:?}, python {want:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(cases.iter().filter(|c| c["global"] == true).count() >= 70);
    assert!(cases.iter().filter(|c| c["private_drive"] == true).count() >= 75);
}

#[test]
fn windows_drive_typing_is_limited_as_in_python() {
    let f = fixture();
    let cases = f["typing"].as_array().unwrap();
    let mut refused = 0;
    for c in cases {
        let text = match c.get("text") {
            Some(t) => format!("type {}", serde_json::to_string(t).unwrap()),
            None => c["line"].as_str().unwrap().to_string(),
        };
        let got = type_too_long(
            &line(&text),
            c["mode"].as_str().unwrap(),
            platform(c["platform"].as_str().unwrap()),
        );
        assert_eq!(
            serde_json::json!(got),
            c["refusal"],
            "{:.30} in {} on {}",
            text,
            c["mode"],
            c["platform"]
        );
        refused += usize::from(got.is_some());
    }
    assert!(
        cases.len() >= 130 && refused >= 6,
        "{} cases, {refused} refused",
        cases.len()
    );
}

#[test]
fn refusals_are_recoverable_in_the_modes_python_allows() {
    let f = fixture();
    for c in f["recovery"].as_array().unwrap() {
        let error = c["error"].as_str().unwrap();
        let mode = c["mode"].as_str().unwrap();
        let got = recoverable(error, mode).is_some();
        assert_eq!(
            got,
            c["recoverable"].as_bool().unwrap(),
            "{error:?} in {mode}"
        );
    }
}

#[test]
fn held_shortcuts_match_python() {
    let f = fixture();
    let Some(cases) = f.get("held_shortcuts").and_then(Value::as_array) else {
        return;
    };
    assert!(cases.len() >= 35, "{} held_shortcuts cases", cases.len());
    let mut failures = vec![];
    for c in cases {
        let text = c["line"].as_str().unwrap();
        let p = platform(c["platform"].as_str().unwrap());
        let held: Vec<&str> = c["held"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| h.as_str().unwrap())
            .collect();
        let cmd = line(text);
        let got = (
            global_shortcut_held(&cmd, p, &held),
            private_drive_shortcut_held(&cmd, p, &held),
        );
        let want = (
            c["global"].as_bool().unwrap(),
            c["private_drive"].as_bool().unwrap(),
        );
        if got != want {
            failures.push(format!(
                "{text} held={held:?} on {p:?}: rust {got:?}, python {want:?}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn recovery_hints_error_codes_and_not_installed_match_python() {
    let f = fixture();
    if let Some(cases) = f.get("recovery_hints").and_then(Value::as_array) {
        for c in cases {
            let error = c["error"].as_str().unwrap();
            let mode = c["mode"].as_str().unwrap();
            assert_eq!(
                recoverable(error, mode),
                c["hint"].as_str(),
                "recoverable({error:?}, {mode:?})"
            );
        }
    }
    if let Some(cases) = f.get("error_codes").and_then(Value::as_array) {
        for c in cases {
            let error = c["error"].as_str().unwrap();
            assert_eq!(error_code(error), c["code"].as_str().unwrap(), "{error:?}");
        }
    }
    if let Some(dr) = f.get("drive_recoverable") {
        assert_eq!(serde_json::json!(DRIVE_RECOVERABLE), *dr);
    }
    if let Some(dh) = f.get("drive_hints").and_then(Value::as_object) {
        for (k, v) in dh {
            assert_eq!(
                DRIVE_HINTS
                    .iter()
                    .find(|(ck, _)| *ck == k)
                    .map(|(_, hv)| *hv),
                v.as_str(),
                "DRIVE_HINTS[{k:?}]"
            );
        }
    }
    if let Some(cases) = f.get("not_installed").and_then(Value::as_array) {
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let want = c["out"]
                .as_str()
                .unwrap()
                .replace("Freefall", "Vitruvian Pilot");
            assert_eq!(
                not_installed(name, c.get("guess").and_then(Value::as_str)),
                want,
                "not_installed({name:?})"
            );
        }
    }
}
