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

//! The real `vrelay permissions --probe`, the hidden mode the running agent
//! reads macOS through (a child per read, because a long-running process
//! keeps its first answers): it prints one line of JSON that the agent's
//! parser reads, exits 0, is not in the usage text, and takes no arguments.
//!
//! Safe by construction: it only reads (no dialog can open from a read), and
//! runs with an emptied environment and scratch HOME and state folders.

use std::path::PathBuf;
use std::process::Command;

use vitruvian_relay_connector::privacy::{state_from_preflight, ProbeReading, ALL};

fn vrelay() -> Command {
    let base = std::env::var_os("TEST_SRCDIR")
        .or_else(|| std::env::var_os("RUNFILES_DIR"))
        .expect("run under bazel test");
    let exe = PathBuf::from(base).join("_main/apps/suites/vitruvian-relay/connector/vrelay");
    assert!(exe.exists(), "no {}", exe.display());
    let root = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("vrelay-probe-{}", std::process::id()));
    std::fs::create_dir_all(root.join("home")).unwrap();
    let mut cmd = Command::new(exe);
    cmd.env_clear()
        .env("HOME", root.join("home"))
        .env("VRELAY_HOME", root.join("state"))
        .env("VRELAY_LOG_DIR", root.join("logs"))
        .env("VRELAY_SECRETS", "file")
        .env("PATH", "/usr/bin:/bin");
    cmd
}

#[test]
fn probe_prints_one_line_the_agent_can_read() {
    let out = vrelay()
        .args(["permissions", "--probe"])
        .output()
        .expect("run vrelay");
    assert!(out.status.success(), "{:?}", out.status);
    let text = String::from_utf8(out.stdout).expect("UTF-8");
    assert_eq!(text.trim_end().lines().count(), 1, "{text}");
    let reading = ProbeReading::parse(&text).unwrap_or_else(|| panic!("unreadable: {text}"));
    if cfg!(target_os = "macos") {
        // Every TCC service the report reads is named, answered or null.
        for s in ALL {
            if let Some(t) = s.tcc_service() {
                assert!(reading.preflight.contains_key(t), "{t} missing from {text}");
                let _ = state_from_preflight(reading.preflight[t]);
            }
        }
    } else {
        // Off macOS there is nothing to read: the probe prints the empty
        // reading (`ProbeReading::none`), still one parseable line.
        assert!(reading.preflight.is_empty(), "{text}");
    }
}

#[test]
fn probe_is_hidden_and_takes_nothing_else() {
    let out = vrelay().output().expect("run vrelay");
    assert!(!out.status.success());
    assert!(
        !String::from_utf8_lossy(&out.stderr).contains("probe"),
        "the usage text must not list the hidden mode"
    );
    let out = vrelay()
        .args(["permissions", "--probe", "x"])
        .output()
        .expect("run vrelay");
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
}
