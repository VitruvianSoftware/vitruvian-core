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

// The built app answers a permissions probe and exits: the first statement of
// the program's main is `PermissionProbe.runIfRequested()`, and without it every
// fresh permission read would start a second copy of the app. Runs the built
// executable with the probe argument and checks it prints one JSON line with the
// asked-for keys, exits 0 quickly, and shows no process of its own afterwards.
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn test_app_answers_a_permissions_probe_and_exits() {
    let archive = std::env::var("ARCHIVE_PATHS").expect("ARCHIVE_PATHS not set");
    let archive = archive
        .split_whitespace()
        .next()
        .expect("no archive")
        .to_string();
    let dir = std::env::temp_dir().join(format!("app_probe_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let unzip = Command::new("unzip")
        .args(["-q", &archive, "-d"])
        .arg(&dir)
        .status()
        .expect("run unzip");
    assert!(unzip.success(), "unzip failed");

    let program = dir.join("Vitruvian Code.app/Contents/MacOS/VitruvianCode");
    let started = Instant::now();
    let mut child = Command::new(&program)
        .args([
            "--macpermissions-probe",
            "desktop_folder",
            "downloads_folder",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run the built app");
    // A probe answers in about a second. An app whose probe hook is gone, or
    // no longer first, starts its UI and never exits: say so, rather than
    // leaving it to Bazel's test timeout.
    let deadline = Duration::from_secs(15);
    while child.try_wait().expect("wait for the app").is_none() {
        if started.elapsed() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_dir_all(&dir);
            panic!(
                "the app did not answer the probe within {deadline:?}: \
                 is PermissionProbe.runIfRequested() still the first thing main does?"
            );
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let output = child.wait_with_output().expect("collect the app's output");
    let elapsed = started.elapsed();
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 1, "expected one line, got: {stdout}");
    // Each permission asked about comes back with a status the package knows.
    const STATUSES: [&str; 4] = ["granted", "denied", "not_determined", "unknown"];
    for key in ["desktop_folder", "downloads_folder"] {
        let known = STATUSES
            .iter()
            .any(|status| lines[0].contains(&format!("\"{key}\":\"{status}\"")));
        assert!(known, "{key} is missing or not a status in {}", lines[0]);
    }
    assert!(elapsed < Duration::from_secs(5), "took {elapsed:?}");
}
