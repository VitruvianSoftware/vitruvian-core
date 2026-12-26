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

//! The acting lock and the provider allow-list against Freefall's Python
//! (`fixtures/egress.json`, written by `fixtures/record_egress.py`):
//!
//! - 258 allow-list checks (provider, decider and live provider specs under
//!   six configs: Freefall's defaults, the user's own picks, allow lists,
//!   `*`, self-hosted servers on and off this computer): the same spec
//!   allowed, or the same refusal;
//! - the acting lock in a scratch home: the same file and permissions, the
//!   same refusal while another run holds it (naming both agents that share
//!   it), taken again once let go, and the same refusal when the lock folder
//!   cannot be made.

use std::collections::BTreeMap;
use std::path::PathBuf;

use pilot_brain::acting::{ActingError, acting_at, lock_path};
use pilot_brain::egress::{Choices, Kind, check, screen_stays_local};
use pilot_brain::providers::Env;
use pilot_brain::session::posts_input;
use serde_json::Value;

fn fixture() -> Value {
    let path = PathBuf::from(std::env::var("EGRESS").expect("EGRESS points at the fixture"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_allow_list_answers_as_python_does() {
    let f = fixture();
    let mut configs = BTreeMap::new();
    for c in f["configs"].as_array().unwrap() {
        let r = &c["resolved"];
        let env: BTreeMap<String, String> = c["env"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
            .collect();
        configs.insert(
            c["name"].as_str().unwrap().to_string(),
            Choices {
                provider: r["provider"].as_str().unwrap().into(),
                decider: r["decider"].as_str().unwrap().into(),
                live_provider: r["live_provider"].as_str().unwrap().into(),
                allowed_providers: strings(&r["allowed_providers"]),
                allowed_deciders: strings(&r["allowed_deciders"]),
                pointer: String::new(),
                dexter_url: String::new(),
                dexter_allow_cleartext: false,
                env: Env(env),
            },
        );
    }
    let cases = f["egress"].as_array().unwrap();
    assert!(cases.len() >= 250, "the fixture lost cases");
    for case in cases {
        let choices = &configs[case["config"].as_str().unwrap()];
        let kind = match case["kind"].as_str().unwrap() {
            "provider" => Kind::Provider,
            "decider" => Kind::Decider,
            _ => Kind::LiveProvider,
        };
        // A spec that is not a string (a number, null) is invalid, as in Python.
        let got = check(kind, case["spec"].as_str(), choices);
        let want = match case.get("ok") {
            Some(ok) => Ok(ok.as_str().unwrap().to_string()),
            None => Err(case["error"].as_str().unwrap().to_string()),
        };
        assert_eq!(
            got, want,
            "{} {} {:.40}",
            case["config"], case["kind"], case["spec"]
        );
    }
}

#[test]
fn screen_stays_local_matches_python() {
    let f = fixture();
    let Some(cases) = f.get("screen_local").and_then(Value::as_array) else {
        return;
    };
    assert!(cases.len() >= 25, "{} screen_local cases", cases.len());
    for case in cases {
        let r = &case["resolved"];
        let env: BTreeMap<String, String> = case["env"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
            .collect();
        let choices = Choices {
            provider: r["provider"].as_str().unwrap().into(),
            decider: r["decider"].as_str().unwrap().into(),
            live_provider: r["live_provider"].as_str().unwrap().into(),
            allowed_providers: strings(&r["allowed_providers"]),
            allowed_deciders: strings(&r["allowed_deciders"]),
            pointer: r["pointer"].as_str().unwrap().into(),
            dexter_url: r["dexter_url"].as_str().unwrap().into(),
            dexter_allow_cleartext: r["dexter_allow_cleartext"].as_bool().unwrap(),
            env: Env(env),
        };
        assert_eq!(
            screen_stays_local(&choices),
            case["local"].as_bool().unwrap(),
            "{case}"
        );
    }
}

/// Python's message with Pilot's wording: Pilot shares Freefall's lock, so
/// its refusal names both agents.
fn pilot_wording(python: &str) -> String {
    python
        .replace(
            "Another Freefall agent is acting",
            "Another agent (Vitruvian Pilot or Freefall) is acting",
        )
        .replace("Freefall cannot create", "Vitruvian Pilot cannot create")
}

/// The two lock tests take turns. Starting a process briefly gives the new
/// process a copy of every open file, the lock file included, until it has
/// started its own program. Tests run as threads of one process, so when
/// `another_process_holding_the_lock_keeps_this_one_out` started its helper
/// just as `the_acting_lock_behaves_as_pythons` let the lock go, the helper's
/// copy still held it and "taken again once let go" failed (1 run in 20 on a
/// busy Mac). Retaking never fails without a process starting alongside.
#[cfg(unix)]
static LOCK_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(unix)]
fn one_lock_test_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    LOCK_TESTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(unix)]
#[test]
fn the_acting_lock_behaves_as_pythons() {
    use std::os::unix::fs::PermissionsExt;
    let _turn = one_lock_test_at_a_time();
    let f = fixture();
    let a = &f["acting"];
    let home = PathBuf::from(
        std::env::var("TEST_TMPDIR").unwrap_or_else(|_| std::env::temp_dir().display().to_string()),
    )
    .join(format!("acting-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();

    let held = acting_at(&home).expect("the first run takes the lock");
    let path = lock_path(&home);
    assert_eq!(
        format!("/{}", path.strip_prefix(&home).unwrap().display()),
        a["path"].as_str().unwrap(),
        "Freefall's lock file, so the two agents exclude each other"
    );
    let mode = |p: &std::path::Path| {
        format!(
            "0o{:o}",
            std::fs::metadata(p).unwrap().permissions().mode() & 0o777
        )
    };
    assert_eq!(
        serde_json::json!([mode(path.parent().unwrap()), mode(&path)]),
        a["modes"],
        "folder and file permissions"
    );
    let busy = acting_at(&home).unwrap_err();
    assert_eq!(busy, ActingError::Busy);
    assert_eq!(
        busy.message(),
        pilot_wording(a["again_while_held"][1].as_str().unwrap())
    );
    assert_eq!(busy.code(), "agent_acting");
    drop(held);
    assert_eq!(a["after_let_go"], "taken");
    assert!(acting_at(&home).is_ok(), "taken again once let go");

    let file_home = home.join("home-is-a-file");
    std::fs::write(&file_home, "").unwrap();
    let refused = acting_at(&file_home).unwrap_err();
    assert_eq!(
        refused.message(),
        pilot_wording(a["unwritable"][1].as_str().unwrap())
    );
    assert_eq!(refused.code(), "acting_lock");
}

#[test]
fn only_modes_that_post_input_take_the_lock() {
    assert!(!posts_input("dry-run"));
    assert!(!posts_input("guide"));
    assert!(posts_input("drive"));
    assert!(posts_input("background"));
}

/// Another process holding the lock (this test binary, run again as the
/// holder) keeps this one out, and its exit lets go: the lock is the OS's
/// flock, the call Python's acting.py makes on the same file.
#[cfg(unix)]
#[test]
fn another_process_holding_the_lock_keeps_this_one_out() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    if let Some(home) = std::env::var_os("PILOT_HOLD_LOCK_IN") {
        // The holder: take the lock, say so, wait for stdin to close.
        let _held = acting_at(std::path::Path::new(&home)).expect("the holder takes the lock");
        println!("held");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        return;
    }
    let _turn = one_lock_test_at_a_time();
    let home = PathBuf::from(
        std::env::var("TEST_TMPDIR").unwrap_or_else(|_| std::env::temp_dir().display().to_string()),
    )
    .join(format!("acting-cross-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "another_process_holding_the_lock_keeps_this_one_out",
            "--exact",
            "--nocapture",
        ])
        .env("PILOT_HOLD_LOCK_IN", &home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    while !line.contains("held") {
        line.clear();
        assert!(
            out.read_line(&mut line).unwrap() > 0,
            "the holder ended before taking the lock"
        );
    }
    assert_eq!(
        acting_at(&home).unwrap_err(),
        ActingError::Busy,
        "the other process holds it"
    );
    drop(child.stdin.take()); // the holder lets go and ends
    child.wait().unwrap();
    assert!(acting_at(&home).is_ok(), "free once the holder is gone");
}
