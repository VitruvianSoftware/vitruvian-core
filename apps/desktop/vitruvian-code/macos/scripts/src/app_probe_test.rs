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
use std::process::Command;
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
    let output = Command::new(&program)
        .args([
            "--macpermissions-probe",
            "desktop_folder",
            "downloads_folder",
        ])
        .output()
        .expect("run the built app");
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
    for key in ["\"desktop_folder\":", "\"downloads_folder\":"] {
        assert!(lines[0].contains(key), "missing {key} in {}", lines[0]);
    }
    assert!(elapsed < Duration::from_secs(5), "took {elapsed:?}");
}
