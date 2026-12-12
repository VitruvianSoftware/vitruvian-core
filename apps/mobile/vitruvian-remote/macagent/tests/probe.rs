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

//! The real agent binary's hidden `--permissions-probe`: the mode the running
//! agent reads macOS through (a short-lived child per request, because a
//! long-running process keeps its first answers). It prints one line of JSON
//! naming every permission it reads, and exits 0.
//!
//! Safe by construction: it only reads (no dialog can open from a read), and
//! runs with an emptied environment.

use std::path::PathBuf;
use std::process::Command;

use vitruvian_remote_macagent::permissions::{parse_probe_line, PROBED, PROBE_FLAG};

fn agent() -> Command {
    let base = std::env::var_os("TEST_SRCDIR")
        .or_else(|| std::env::var_os("RUNFILES_DIR"))
        .expect("run under bazel test");
    let exe = PathBuf::from(base).join("_main/apps/mobile/vitruvian-remote/macagent/macagent");
    assert!(exe.exists(), "no {}", exe.display());
    let mut cmd = Command::new(exe);
    cmd.env_clear().env("PATH", "/usr/bin:/bin");
    cmd
}

#[test]
fn probe_prints_one_line_with_every_service() {
    let out = agent().arg(PROBE_FLAG).output().expect("run the agent");
    assert!(out.status.success(), "{:?}", out.status);
    let text = String::from_utf8(out.stdout).expect("UTF-8");
    assert_eq!(text.trim_end().lines().count(), 1, "{text}");
    let read = parse_probe_line(&text).unwrap_or_else(|| panic!("unreadable: {text}"));
    let names: Vec<&str> = read.iter().map(|(n, _)| *n).collect();
    assert_eq!(names, PROBED, "{text}");
    for name in PROBED {
        assert!(
            text.contains(&format!("\"{name}\":")),
            "{name} missing: {text}"
        );
    }
}
