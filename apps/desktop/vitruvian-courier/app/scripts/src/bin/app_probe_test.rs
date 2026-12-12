// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

// The built app answers a permissions probe and exits: `CourierLauncher.main` calls
// `PermissionProbe.runIfRequested()` first, and without it every fresh permission read would
// start a second copy of the app. Runs the built executable with the probe argument and checks
// it prints one JSON line with the asked-for keys, exits 0 quickly, and does not hang.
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

    let program = dir.join("Vitruvian Courier.app/Contents/MacOS/VitruvianCourier");
    let started = Instant::now();
    let output = Command::new(&program)
        .args(["--macpermissions-probe", "contacts", "downloads_folder"])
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
    for key in ["\"contacts\":", "\"downloads_folder\":"] {
        assert!(lines[0].contains(key), "missing {key} in {}", lines[0]);
    }
    assert!(elapsed < Duration::from_secs(5), "took {elapsed:?}");
}
