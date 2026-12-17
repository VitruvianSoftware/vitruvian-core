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

//! Installs an Android APK on an attached device or emulator, launches one
//! activity, and fails when the app does not start: no first frame, a crash,
//! a linkage error from the app's own process, or the process gone after the
//! settle period. A compile-only check cannot catch any of these; #2197 (a
//! class-resolution failure that killed Vitruvian Remote before its first
//! frame) compiled cleanly and shipped with every check green.
//!
//! Configured entirely through the environment, which the
//! `android_launch_test` macro in `//packages/android-launch-test:defs.bzl`
//! sets: `APK` (an rlocation path), `APP_PACKAGE`, `APP_ACTIVITY`, and the
//! optional `LAUNCH_TIMEOUT_S` and `SETTLE_S`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

/// Looks up one environment variable by name.
///
/// The lookups below take one of these instead of reading the process
/// environment, so tests can hand in their own values. Rust runs a crate's
/// tests as threads of one process, and the environment belongs to the
/// whole process, so tests that set real variables overwrite each other's
/// values mid-run.
pub type EnvLookup<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The real process environment.
pub fn process_env(key: &str) -> Option<String> {
    env::var(key).ok()
}

pub fn rlocation(runfile: &str) -> Option<PathBuf> {
    rlocation_with_env(runfile, &process_env)
}

/// [`rlocation`], reading `RUNFILES_DIR` and `RUNFILES_MANIFEST_FILE`
/// through `env` instead of the process environment.
pub fn rlocation_with_env(runfile: &str, env: EnvLookup) -> Option<PathBuf> {
    if let Some(runfiles_dir) = env("RUNFILES_DIR") {
        let candidate = PathBuf::from(&runfiles_dir).join(runfile);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    if let Some(manifest_file) = env("RUNFILES_MANIFEST_FILE") {
        if let Ok(content) = fs::read_to_string(&manifest_file) {
            let prefix = format!("{} ", runfile);
            for line in content.lines() {
                if let Some(rest) = line.strip_prefix(&prefix) {
                    let p = PathBuf::from(rest);
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
    }

    None
}

pub fn find_adb_path<F: Fn(&Path) -> bool>(is_executable: F) -> Option<PathBuf> {
    find_adb_path_with_env(is_executable, &process_env)
}

/// [`find_adb_path`], reading `ADB`, `PATH`, `HOME`, `ANDROID_HOME` and
/// `ANDROID_SDK_ROOT` through `env` instead of the process environment.
pub fn find_adb_path_with_env<F: Fn(&Path) -> bool>(
    is_executable: F,
    env: EnvLookup,
) -> Option<PathBuf> {
    if let Some(adb) = env("ADB") {
        let p = PathBuf::from(&adb);
        if is_executable(&p) {
            return Some(p);
        }
    }

    if let Some(path_var) = env("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("adb");
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }

    let home = env("HOME").unwrap_or_default();
    let candidates: Vec<PathBuf> = vec![
        env("ANDROID_HOME")
            .filter(|s| !s.is_empty())
            .map(|s| PathBuf::from(s).join("platform-tools/adb")),
        env("ANDROID_SDK_ROOT")
            .filter(|s| !s.is_empty())
            .map(|s| PathBuf::from(s).join("platform-tools/adb")),
        if !home.is_empty() {
            Some(PathBuf::from(&home).join("Library/Android/sdk/platform-tools/adb"))
        } else {
            None
        },
        if !home.is_empty() {
            Some(PathBuf::from(&home).join("Android/Sdk/platform-tools/adb"))
        } else {
            None
        },
        Some(PathBuf::from(
            "/opt/homebrew/share/android-commandlinetools/platform-tools/adb",
        )),
        Some(PathBuf::from("/usr/local/bin/adb")),
        Some(PathBuf::from("/opt/homebrew/bin/adb")),
    ]
    .into_iter()
    .flatten()
    .collect();

    for candidate in candidates {
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }

    None
}

pub fn parse_device_list(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 && parts[1] == "device" && parts[0] != "List" {
                Some(parts[0].to_string())
            } else {
                None
            }
        })
        .collect()
}

pub fn pick_device(adb: &Path) -> Result<String, String> {
    if let Ok(serial) = env::var("ANDROID_SERIAL") {
        if !serial.is_empty() {
            return Ok(serial);
        }
    }

    let output = Command::new(adb)
        .arg("devices")
        .output()
        .map_err(|e| format!("failed to run adb devices: {}", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let devices = parse_device_list(&stdout);

    match devices.len() {
        0 => Err("ERROR: no attached device. Boot an emulator or plug in a phone.".to_string()),
        1 => Ok(devices[0].clone()),
        n => {
            let list = devices.join("\n");
            Err(format!(
                "ERROR: {} devices attached; set ANDROID_SERIAL to choose one:\n{}",
                n, list
            ))
        }
    }
}

pub fn logcat_contains_displayed(logcat: &str, pkg: &str, activity: &str) -> Option<String> {
    let pattern = format!("Displayed {}/{}", pkg, activity);
    for line in logcat.lines() {
        if line.contains(&pattern) {
            return Some(line.to_string());
        }
    }
    None
}

/// True when `name` is one of `pkg`'s processes: the main process, named
/// exactly `pkg`, or a secondary one Android names `pkg:<suffix>`. A
/// different package that only shares the prefix (`com.example.sub` for
/// `com.example`) is not.
pub fn process_name_matches(name: &str, pkg: &str) -> bool {
    match name.strip_prefix(pkg) {
        Some("") => true,
        Some(rest) => rest.starts_with(':'),
        None => false,
    }
}

/// The process names a crash report names: `Process: <name>, PID: ...` for a
/// Java crash, and `>>> <name> <<<` for a native (tombstone) crash.
fn crash_process_names(text: &str) -> Vec<&str> {
    let mut names = Vec::new();
    for line in text.lines() {
        if let Some(i) = line.find("Process: ") {
            let rest = &line[i + "Process: ".len()..];
            let end = rest
                .find(|c: char| c == ',' || c.is_whitespace())
                .unwrap_or(rest.len());
            names.push(&rest[..end]);
        }
        if let Some(i) = line.find(">>> ") {
            let rest = &line[i + ">>> ".len()..];
            if let Some(end) = rest.find(" <<<") {
                names.push(&rest[..end]);
            }
        }
    }
    names
}

/// True when the crash buffer holds a crash, Java or native, from one of
/// `pkg`'s processes (see process_name_matches).
pub fn crash_buffer_has_pkg(crash_text: &str, pkg: &str) -> bool {
    crash_process_names(crash_text)
        .iter()
        .any(|n| process_name_matches(n, pkg))
}

/// Pids of every process of `pkg`, from `ps -A -o PID,NAME` output: the main
/// process and any `pkg:<suffix>` secondary process, in the order listed.
pub fn parse_app_pids(ps_output: &str, pkg: &str) -> Vec<String> {
    ps_output
        .lines()
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let pid = cols.next()?;
            let name = cols.last()?;
            if !pid.bytes().all(|c| c.is_ascii_digit()) {
                return None; // the header row
            }
            process_name_matches(name, pkg).then(|| pid.to_string())
        })
        .collect()
}

/// The main process's pid (the one named exactly `pkg`) from the same output.
pub fn parse_main_pid(ps_output: &str, pkg: &str) -> Option<String> {
    ps_output.lines().find_map(|line| {
        let mut cols = line.split_whitespace();
        let pid = cols.next()?;
        let name = cols.last()?;
        (name == pkg && pid.bytes().all(|c| c.is_ascii_digit())).then(|| pid.to_string())
    })
}

/// What one look at the device during the watch window found.
#[derive(Debug, PartialEq)]
pub enum WatchVerdict {
    /// Still up, nothing crashed.
    Running,
    /// A crash report for the package; carries the report to print.
    Crashed(String),
    /// No main process any more, and no crash report explains why.
    Gone,
    /// The main process is a different one than at the first frame: the app
    /// died and Android started it again.
    Restarted { was: String, now: String },
}

/// Judges one poll of the watch window from the crash buffer, the main log
/// and `ps` output. A crash report wins over the process state, since it
/// says why the process went.
pub fn judge_watch(
    crash_text: &str,
    logcat: &str,
    ps_output: &str,
    pkg: &str,
    first_pid: &str,
) -> WatchVerdict {
    if crash_buffer_has_pkg(crash_text, pkg) {
        let report: Vec<&str> = crash_text.lines().take(40).collect();
        return WatchVerdict::Crashed(report.join("\n"));
    }
    if let Some(excerpt) = fatal_excerpt(logcat, pkg) {
        return WatchVerdict::Crashed(excerpt);
    }
    match parse_main_pid(ps_output, pkg) {
        None => WatchVerdict::Gone,
        Some(now) if now != first_pid => WatchVerdict::Restarted {
            was: first_pid.to_string(),
            now,
        },
        Some(_) => WatchVerdict::Running,
    }
}

/// The activity's fully qualified class name: WindowManager titles a window
/// `<package>/<class>` with the class spelled out, while the manifest and
/// `am start` accept the relative `.MainActivity`.
pub fn qualified_activity(pkg: &str, activity: &str) -> String {
    if activity.starts_with('.') {
        format!("{}{}", pkg, activity)
    } else {
        activity.to_string()
    }
}

/// True when `dumpsys window windows` shows the activity's own window drawn
/// (`mDrawState=HAS_DRAWN`) and on screen.
///
/// The first-frame log line is not enough on its own: when an activity opens
/// another one as it starts, typically the system permission dialog,
/// ActivityTaskManager reports "Displayed" for the dialog and never for the
/// app's activity underneath, although that activity drew. Vitruvian Wand
/// does exactly this on a fresh install.
pub fn window_has_drawn(dump: &str, pkg: &str, activity: &str) -> bool {
    let title = format!(" {}/{}}}", pkg, qualified_activity(pkg, activity));
    let mut in_block = false;
    let mut drawn = false;
    let mut shown = false;
    for line in dump.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("Window #") {
            if in_block && drawn && shown {
                return true;
            }
            in_block = trimmed.contains(&title);
            drawn = false;
            shown = false;
            continue;
        }
        if in_block {
            if line.contains("mDrawState=HAS_DRAWN") {
                drawn = true;
            }
            if line.contains("shown=true") {
                shown = true;
            }
        }
    }
    in_block && drawn && shown
}

/// True when the main log holds an AndroidRuntime `FATAL EXCEPTION` for
/// `pkg`. The crash buffer normally carries the same report, but a device
/// that drops or rotates that buffer would otherwise hide the crash, so the
/// main log is read as a second source. The `Process:` line follows the
/// `FATAL EXCEPTION` line within a few lines.
pub fn logcat_has_fatal_for_pkg(logcat: &str, pkg: &str) -> bool {
    fatal_excerpt(logcat, pkg).is_some()
}

/// The crash report itself: the `FATAL EXCEPTION` line for `pkg` and the
/// stack trace after it (up to 40 lines), which is what a failure should
/// show rather than whatever system chatter happens to end the log.
pub fn fatal_excerpt(logcat: &str, pkg: &str) -> Option<String> {
    let lines: Vec<&str> = logcat.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        if line.contains("FATAL EXCEPTION") {
            let end = (i + 6).min(lines.len());
            if lines[i..end].iter().any(|l| {
                crash_process_names(l)
                    .iter()
                    .any(|n| process_name_matches(n, pkg))
            }) {
                let stop = (i + 40).min(lines.len());
                return Some(lines[i..stop].join("\n"));
            }
        }
    }
    None
}

/// Lines from the app's own process that report a linkage error: a class or
/// method the code was compiled against but the APK does not contain. This
/// is the failure a dependency upgrade causes (one library calling into a
/// version of another that no longer has the method), and an app or library
/// that catches the error keeps running with a broken feature, so a frame
/// and a live process do not rule it out.
///
/// ART's "Rejecting re-init on previously-failed class" lines are skipped:
/// the verifier prints them when it probes an optional class that a library
/// deliberately does without, and they do not mean a call failed.
pub fn linkage_errors(app_logcat: &str) -> Vec<String> {
    app_logcat
        .lines()
        .filter(|l| l.contains("NoClassDefFoundError") || l.contains("NoSuchMethodError"))
        .filter(|l| !l.contains("Rejecting re-init on previously-failed class"))
        .map(|l| l.to_string())
        .collect()
}

fn adb_cmd(adb: &Path, serial: &str) -> Command {
    let mut cmd = Command::new(adb);
    cmd.args(["-s", serial]);
    cmd
}

fn capture_evidence(adb: &Path, serial: &str, outdir: &Path) {
    let logcat_file = outdir.join("logcat.txt");
    if let Ok(output) = adb_cmd(adb, serial).args(["logcat", "-d"]).output() {
        let _ = fs::write(&logcat_file, &output.stdout);
    }

    let crash_file = outdir.join("crash.txt");
    if let Ok(output) = adb_cmd(adb, serial)
        .args(["logcat", "-b", "crash", "-d"])
        .output()
    {
        let _ = fs::write(&crash_file, &output.stdout);
    }

    let _ = adb_cmd(adb, serial)
        .args(["shell", "screencap", "-p", "/sdcard/launch_test.png"])
        .output();
    let _ = adb_cmd(adb, serial)
        .args(["pull", "/sdcard/launch_test.png"])
        .arg(outdir.join("screen.png"))
        .output();
    let _ = adb_cmd(adb, serial)
        .args(["shell", "rm", "-f", "/sdcard/launch_test.png"])
        .output();
}

fn is_file_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(p) {
            return meta.is_file() && (meta.permissions().mode() & 0o111 != 0);
        }
        false
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

fn print_tail(file: &Path, n: usize) {
    eprintln!("Last {} logcat lines:", n);
    if let Ok(content) = fs::read_to_string(file) {
        let lines: Vec<&str> = content.lines().collect();
        let start = lines.len().saturating_sub(n);
        for line in &lines[start..] {
            eprintln!("{}", line);
        }
    }
}

pub fn run(_args: &[String]) -> i32 {
    let pkg = match env::var("APP_PACKAGE") {
        Ok(v) if !v.is_empty() => v,
        _ => {
            eprintln!("ERROR: APP_PACKAGE must be set by the BUILD rule");
            return 1;
        }
    };
    let activity = match env::var("APP_ACTIVITY") {
        Ok(v) if !v.is_empty() => v,
        _ => {
            eprintln!("ERROR: APP_ACTIVITY must be set by the BUILD rule");
            return 1;
        }
    };
    let launch_timeout_s: u64 = env::var("LAUNCH_TIMEOUT_S")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(90);
    let settle_s: u64 = env::var("SETTLE_S")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(15);

    let apk_runfile = match env::var("APK") {
        Ok(v) if !v.is_empty() => v,
        _ => {
            eprintln!("ERROR: APK env var must be set by the BUILD rule");
            return 1;
        }
    };

    let apk = match rlocation(&apk_runfile) {
        Some(p) if p.is_file() => p,
        Some(p) => {
            eprintln!("ERROR: cannot read the APK at '{}'", p.display());
            return 1;
        }
        None => {
            eprintln!("ERROR: cannot locate the APK runfile '{}'", apk_runfile);
            return 1;
        }
    };

    let adb = match find_adb_path(is_file_executable) {
        Some(p) => p,
        None => {
            eprintln!(
                "ERROR: no adb found.\n\n\
                 This test drives a real device or emulator, so it needs the platform-tools\n\
                 adb and a device already attached.\n\n\
                 If you are seeing this in CI, check FIRST whether the test ran remotely --\n\
                 a remote executor has neither adb nor the emulator, however healthy the\n\
                 runner's own device is. The target carries \"no-remote\" for that reason.\n\n\
                 Locally, Bazel scrubs PATH for tests, so pass the environment through\n\
                 explicitly:\n\n\
                   bazel test {} \\\n\
                     --test_env=ANDROID_HOME --test_env=PATH --test_output=all\n\n\
                 In CI the android-emulator composite action puts adb on the default PATH\n\
                 and boots a device before this runs.",
                env::var("TEST_TARGET").unwrap_or_else(|_| "<this target>".to_string())
            );
            return 1;
        }
    };

    let serial = match pick_device(&adb) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    println!("device: {}", serial);

    let outdir = env::var("TEST_UNDECLARED_OUTPUTS_DIR")
        .or_else(|_| env::var("TMPDIR"))
        .unwrap_or_else(|_| "/tmp".to_string());
    let outdir = PathBuf::from(&outdir);
    let _ = fs::create_dir_all(&outdir);

    struct EvidenceGuard<'a> {
        adb: &'a Path,
        serial: &'a str,
        outdir: &'a Path,
    }
    impl<'a> Drop for EvidenceGuard<'a> {
        fn drop(&mut self) {
            capture_evidence(self.adb, self.serial, self.outdir);
        }
    }
    let _guard = EvidenceGuard {
        adb: &adb,
        serial: &serial,
        outdir: &outdir,
    };

    println!("waiting for the device to finish booting");
    let _ = adb_cmd(&adb, &serial).arg("wait-for-device").status();

    let boot_deadline = Instant::now() + Duration::from_secs(launch_timeout_s);
    loop {
        if let Ok(output) = adb_cmd(&adb, &serial)
            .args(["shell", "getprop", "sys.boot_completed"])
            .output()
        {
            let val = String::from_utf8_lossy(&output.stdout)
                .trim()
                .replace('\r', "");
            if val == "1" {
                break;
            }
        }
        if Instant::now() >= boot_deadline {
            eprintln!(
                "ERROR: device never reported sys.boot_completed within {}s",
                launch_timeout_s
            );
            return 1;
        }
        thread::sleep(Duration::from_secs(2));
    }

    let _ = adb_cmd(&adb, &serial).args(["uninstall", &pkg]).output();

    println!("installing {}", apk.display());
    let install_status = adb_cmd(&adb, &serial)
        .args(["install", "-r"])
        .arg(&apk)
        .status();
    match install_status {
        Ok(s) if s.success() => {}
        Ok(s) => {
            eprintln!(
                "ERROR: adb install failed with exit code {}",
                s.code().unwrap_or(-1)
            );
            return 1;
        }
        Err(e) => {
            eprintln!("ERROR: failed to run adb install: {}", e);
            return 1;
        }
    }

    let _ = adb_cmd(&adb, &serial)
        .args(["logcat", "-b", "all", "-c"])
        .output()
        .or_else(|_| adb_cmd(&adb, &serial).args(["logcat", "-c"]).output());

    println!("launching {}/{}", pkg, activity);
    let _ = adb_cmd(&adb, &serial)
        .args([
            "shell",
            "am",
            "start",
            "-n",
            &format!("{}/{}", pkg, activity),
        ])
        .status();

    println!("waiting for the first frame");
    let logcat_file = outdir.join("logcat.txt");
    let crash_file = outdir.join("crash.txt");
    let frame_deadline = Instant::now() + Duration::from_secs(launch_timeout_s);
    let mut displayed = String::new();

    while Instant::now() < frame_deadline {
        if let Ok(output) = adb_cmd(&adb, &serial).args(["logcat", "-d"]).output() {
            let logcat = String::from_utf8_lossy(&output.stdout);
            let _ = fs::write(&logcat_file, &output.stdout);
            if let Some(excerpt) = fatal_excerpt(&logcat, &pkg) {
                eprintln!("ERROR: {} crashed before drawing its first frame:", pkg);
                eprintln!("{}", excerpt);
                return 1;
            }
            if let Some(line) = logcat_contains_displayed(&logcat, &pkg, &activity) {
                displayed = line;
                break;
            }
            // Something displayed, but not our activity: maybe a dialog the
            // app opened on top of itself. Ask WindowManager whether the
            // activity's own window drew.
            if logcat.contains("ActivityTaskManager: Displayed ") {
                if let Ok(out) = adb_cmd(&adb, &serial)
                    .args(["shell", "dumpsys", "window", "windows"])
                    .output()
                {
                    if window_has_drawn(&String::from_utf8_lossy(&out.stdout), &pkg, &activity) {
                        displayed = format!(
                            "{}/{} window drawn (another activity, such as a permission dialog, is on top of it)",
                            pkg, activity
                        );
                        break;
                    }
                }
            }
        }

        if let Ok(output) = adb_cmd(&adb, &serial)
            .args(["logcat", "-b", "crash", "-d"])
            .output()
        {
            let crash_text = String::from_utf8_lossy(&output.stdout);
            let _ = fs::write(&crash_file, &output.stdout);
            if crash_buffer_has_pkg(&crash_text, &pkg) {
                eprintln!("ERROR: {} crashed before drawing its first frame:", pkg);
                for (i, line) in crash_text.lines().enumerate() {
                    if i >= 40 {
                        break;
                    }
                    eprintln!("{}", line);
                }
                return 1;
            }
        }

        thread::sleep(Duration::from_secs(2));
    }

    if displayed.is_empty() {
        eprintln!(
            "ERROR: {}/{} never drew a frame within {}s.",
            pkg, activity, launch_timeout_s
        );
        print_tail(&logcat_file, 60);
        return 1;
    }

    if let Some(pos) = displayed.find("ActivityTaskManager: ") {
        println!(
            "first frame: {}",
            &displayed[pos + "ActivityTaskManager: ".len()..]
        );
    } else {
        println!("first frame: {}", displayed);
    }

    let ps = |adb: &Path, serial: &str| -> String {
        adb_cmd(adb, serial)
            .args(["shell", "ps", "-A", "-o", "PID,NAME"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).replace('\r', ""))
            .unwrap_or_default()
    };

    let first_ps = ps(&adb, &serial);
    let Some(first_pid) = parse_main_pid(&first_ps, &pkg) else {
        eprintln!("ERROR: {} drew a frame but has no running process.", pkg);
        print_tail(&logcat_file, 60);
        return 1;
    };

    // Watch the app for the whole window, not once at its end: a crash a
    // few seconds after the first frame (a delayed task, a late callback)
    // is still a startup crash, and the first sign of it fails the test.
    // Every pid the app had along the way is kept for the linkage scan, so
    // a secondary process that came and went is still read.
    println!("watching for {}s", settle_s);
    let mut seen_pids: Vec<String> = parse_app_pids(&first_ps, &pkg);
    let watch_end = Instant::now() + Duration::from_secs(settle_s);
    loop {
        let crash_out = adb_cmd(&adb, &serial)
            .args(["logcat", "-b", "crash", "-d"])
            .output()
            .map(|o| o.stdout)
            .unwrap_or_default();
        let _ = fs::write(&crash_file, &crash_out);
        let log_out = adb_cmd(&adb, &serial)
            .args(["logcat", "-d"])
            .output()
            .map(|o| o.stdout)
            .unwrap_or_default();
        let _ = fs::write(&logcat_file, &log_out);
        let ps_out = ps(&adb, &serial);
        for p in parse_app_pids(&ps_out, &pkg) {
            if !seen_pids.contains(&p) {
                seen_pids.push(p);
            }
        }

        match judge_watch(
            &String::from_utf8_lossy(&crash_out),
            &String::from_utf8_lossy(&log_out),
            &ps_out,
            &pkg,
            &first_pid,
        ) {
            WatchVerdict::Running => {}
            WatchVerdict::Crashed(report) => {
                eprintln!("ERROR: {} crashed after its first frame:", pkg);
                eprintln!("{}", report);
                return 1;
            }
            WatchVerdict::Gone => {
                eprintln!(
                    "ERROR: {} stopped running after its first frame and left no crash report.",
                    pkg
                );
                print_tail(&logcat_file, 60);
                return 1;
            }
            WatchVerdict::Restarted { was, now } => {
                eprintln!(
                    "ERROR: {} died after its first frame and was started again (pid {} -> {}).",
                    pkg, was, now
                );
                print_tail(&logcat_file, 60);
                return 1;
            }
        }

        if Instant::now() >= watch_end {
            break;
        }
        thread::sleep(Duration::from_secs(1));
    }

    let mut app_log = String::new();
    for p in &seen_pids {
        if let Ok(output) = adb_cmd(&adb, &serial)
            .args(["logcat", "-d", &format!("--pid={}", p)])
            .output()
        {
            app_log.push_str(&String::from_utf8_lossy(&output.stdout));
        }
    }
    let _ = fs::write(outdir.join("app_logcat.txt"), &app_log);
    let errors = linkage_errors(&app_log);
    if !errors.is_empty() {
        eprintln!(
            "ERROR: {} is running, but its processes logged {} linkage error(s): a class or\n\
             method it was built against is missing at run time. The app swallowed it,\n\
             so a feature is broken even though nothing crashed:",
            pkg,
            errors.len()
        );
        for line in errors.iter().take(20) {
            eprintln!("{}", line);
        }
        return 1;
    }

    println!(
        "ok: {} drew its first frame and stayed up for {}s (pids {})",
        pkg,
        settle_s,
        seen_pids.join(" ")
    );
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::fs;
    use std::path::PathBuf;

    /// A stand-in environment holding exactly `pairs`, so a test never
    /// reads or writes the process environment the other tests share.
    fn fake_env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |key| map.get(key).cloned()
    }

    /// A fresh, empty folder for one test. Bazel runs several copies of
    /// this test binary at once (for example with --runs_per_test), so the
    /// name carries the process id and the folder sits under Bazel's
    /// per-test temp dir when there is one.
    fn scratch_dir(name: &str) -> PathBuf {
        let base = env::var("TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| env::temp_dir());
        let dir = base.join(format!("launch_test_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rlocation_via_runfiles_dir() {
        let dir = scratch_dir("rlocation");
        let target = dir.join("my_runfile.txt");
        fs::write(&target, "content").unwrap();

        let env = fake_env(&[("RUNFILES_DIR", dir.to_str().unwrap())]);
        let result = rlocation_with_env("my_runfile.txt", &env);

        assert_eq!(result, Some(target));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rlocation_via_manifest() {
        let dir = scratch_dir("manifest");
        let real_file = dir.join("real.apk");
        fs::write(&real_file, "apk data").unwrap();

        let manifest = dir.join("manifest.txt");
        fs::write(&manifest, format!("some/runfile {}", real_file.display())).unwrap();

        let env = fake_env(&[("RUNFILES_MANIFEST_FILE", manifest.to_str().unwrap())]);
        let result = rlocation_with_env("some/runfile", &env);

        assert_eq!(result, Some(real_file));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rlocation_missing_returns_none() {
        assert_eq!(rlocation_with_env("nonexistent", &fake_env(&[])), None);
    }

    #[test]
    fn find_adb_from_adb_env() {
        let found = find_adb_path_with_env(|p| p == Path::new("/custom/adb"), &fake_env(&[]));
        assert_eq!(found, None);

        let env = fake_env(&[("ADB", "/custom/adb")]);
        let found = find_adb_path_with_env(|p| p == Path::new("/custom/adb"), &env);
        assert_eq!(found, Some(PathBuf::from("/custom/adb")));
    }

    #[test]
    fn find_adb_from_path() {
        let env = fake_env(&[("PATH", "/nope:/tools/bin")]);
        let found = find_adb_path_with_env(|p| p == Path::new("/tools/bin/adb"), &env);
        assert_eq!(found, Some(PathBuf::from("/tools/bin/adb")));
    }

    #[test]
    fn find_adb_from_android_home() {
        let env = fake_env(&[("PATH", ""), ("ANDROID_HOME", "/sdk")]);
        let found = find_adb_path_with_env(|p| p == Path::new("/sdk/platform-tools/adb"), &env);
        assert_eq!(found, Some(PathBuf::from("/sdk/platform-tools/adb")));
    }

    #[test]
    fn find_adb_homebrew_fallback() {
        let env = fake_env(&[("PATH", "")]);
        let found = find_adb_path_with_env(|p| p == Path::new("/opt/homebrew/bin/adb"), &env);
        assert_eq!(found, Some(PathBuf::from("/opt/homebrew/bin/adb")));
    }

    #[test]
    fn find_adb_nothing_found() {
        let env = fake_env(&[("PATH", ""), ("HOME", "/nonexistent")]);
        let found = find_adb_path_with_env(|_| false, &env);
        assert_eq!(found, None);
    }

    #[test]
    fn parse_device_list_single() {
        let output = "List of devices attached\nemulator-5554\tdevice\n\n";
        let devices = parse_device_list(output);
        assert_eq!(devices, vec!["emulator-5554"]);
    }

    #[test]
    fn parse_device_list_multiple() {
        let output = "List of devices attached\n\
                      emulator-5554\tdevice\n\
                      192.168.1.2:5555\tdevice\n\n";
        let devices = parse_device_list(output);
        assert_eq!(devices, vec!["emulator-5554", "192.168.1.2:5555"]);
    }

    #[test]
    fn parse_device_list_empty() {
        let output = "List of devices attached\n\n";
        let devices = parse_device_list(output);
        assert!(devices.is_empty());
    }

    #[test]
    fn parse_device_list_unauthorized() {
        let output = "List of devices attached\nemulator-5554\tunauthorized\n\n";
        let devices = parse_device_list(output);
        assert!(devices.is_empty());
    }

    #[test]
    fn parse_device_list_offline_and_device() {
        let output = "List of devices attached\n\
                      ABC123\toffline\n\
                      DEF456\tdevice\n\n";
        let devices = parse_device_list(output);
        assert_eq!(devices, vec!["DEF456"]);
    }

    #[test]
    fn logcat_displayed_match() {
        let logcat = "10-01 12:00:00.000  1234  1234 I ActivityTaskManager: Displayed com.example/.MainActivity: +500ms\n\
                      10-01 12:00:01.000  1234  1234 I SomeOther: noise\n";
        let result = logcat_contains_displayed(logcat, "com.example", ".MainActivity");
        assert!(result.is_some());
        assert!(result
            .unwrap()
            .contains("Displayed com.example/.MainActivity"));
    }

    #[test]
    fn logcat_displayed_no_match() {
        let logcat = "10-01 12:00:00.000  1234  1234 I ActivityTaskManager: Displayed com.other/.Other: +500ms\n";
        assert!(logcat_contains_displayed(logcat, "com.example", ".MainActivity").is_none());
    }

    #[test]
    fn logcat_displayed_empty() {
        assert!(logcat_contains_displayed("", "com.example", ".Main").is_none());
    }

    #[test]
    fn crash_buffer_detected() {
        let crash = "10-01 12:00:00.000 E AndroidRuntime: FATAL EXCEPTION: main\n\
                     10-01 12:00:00.000 E AndroidRuntime: Process: com.example, PID: 1234\n";
        assert!(crash_buffer_has_pkg(crash, "com.example"));
    }

    #[test]
    fn crash_buffer_no_match() {
        let crash = "10-01 12:00:00.000 E AndroidRuntime: Process: com.other, PID: 1234\n";
        assert!(!crash_buffer_has_pkg(crash, "com.example"));
    }

    #[test]
    fn crash_buffer_empty() {
        assert!(!crash_buffer_has_pkg("", "com.example"));
    }

    const WINDOWS: &str = "WINDOW MANAGER WINDOWS (dumpsys window windows)
  Window #8 Window{f35deae u0 com.google.android.permissioncontroller/com.android.permissioncontroller.permission.ui.GrantPermissionsActivity}:
    mHasSurface=true isReadyForDisplay()=true mWindowRemovalAllowed=false
      Surface: shown=true      mDrawState=HAS_DRAWN       mLastHidden=false
  Window #9 Window{77de838 u0 com.example/com.example.MainActivity}:
    mHasSurface=true isReadyForDisplay()=true mWindowRemovalAllowed=false
      Surface: shown=true      mDrawState=HAS_DRAWN       mLastHidden=false
    isOnScreen=true
  Window #10 Window{1 u0 com.other/com.other.Main}:
      Surface: shown=false      mDrawState=DRAW_PENDING       mLastHidden=true
";

    #[test]
    fn qualified_activity_expands_only_relative_names() {
        assert_eq!(
            qualified_activity("com.example", ".MainActivity"),
            "com.example.MainActivity"
        );
        assert_eq!(
            qualified_activity("com.example", "org.x.Main"),
            "org.x.Main"
        );
    }

    #[test]
    fn drawn_window_under_a_dialog_counts() {
        assert!(window_has_drawn(WINDOWS, "com.example", ".MainActivity"));
        assert!(window_has_drawn(
            WINDOWS,
            "com.example",
            "com.example.MainActivity"
        ));
    }

    #[test]
    fn undrawn_or_absent_window_does_not_count() {
        assert!(!window_has_drawn(WINDOWS, "com.other", ".Main"));
        assert!(!window_has_drawn(WINDOWS, "com.example", ".OtherActivity"));
        assert!(!window_has_drawn("", "com.example", ".MainActivity"));
    }

    #[test]
    fn drawn_state_of_the_next_window_is_not_borrowed() {
        // Our window pending, the next one drawn: must not read as ours.
        let dump = "  Window #1 Window{a u0 com.example/com.example.MainActivity}:
      Surface: shown=false      mDrawState=DRAW_PENDING
  Window #2 Window{b u0 com.other/com.other.Main}:
      Surface: shown=true      mDrawState=HAS_DRAWN
";
        assert!(!window_has_drawn(dump, "com.example", ".MainActivity"));
    }

    #[test]
    fn a_package_prefix_does_not_match_a_longer_package() {
        let dump = "  Window #1 Window{a u0 com.example.sub/com.example.sub.MainActivity}:
      Surface: shown=true      mDrawState=HAS_DRAWN
";
        assert!(!window_has_drawn(
            dump,
            "com.example",
            "com.example.sub.MainActivity"
        ));
    }

    #[test]
    fn fatal_in_main_log_is_found_for_the_package() {
        let log = "12-03 10:00:00.000  4321  4321 E AndroidRuntime: FATAL EXCEPTION: main\n\
                   12-03 10:00:00.000  4321  4321 E AndroidRuntime: Process: com.example, PID: 4321\n\
                   12-03 10:00:00.000  4321  4321 E AndroidRuntime: java.lang.RuntimeException: boom\n";
        assert!(logcat_has_fatal_for_pkg(log, "com.example"));
        let excerpt = fatal_excerpt(log, "com.example").unwrap();
        assert!(excerpt
            .starts_with("12-03 10:00:00.000  4321  4321 E AndroidRuntime: FATAL EXCEPTION: main"));
        assert!(excerpt.contains("java.lang.RuntimeException: boom"));
    }

    #[test]
    fn fatal_for_another_package_is_ignored() {
        let log = "E AndroidRuntime: FATAL EXCEPTION: main\n\
                   E AndroidRuntime: Process: com.other, PID: 1\n";
        assert!(!logcat_has_fatal_for_pkg(log, "com.example"));
    }

    #[test]
    fn process_line_without_a_fatal_header_is_not_a_crash() {
        // ActivityManager prints "Process: pkg" in ordinary start lines too.
        let log = "I ActivityManager: Start proc 1:com.example/u0a1 for top-activity\n\
                   I Something: Process: com.example started\n";
        assert!(!logcat_has_fatal_for_pkg(log, "com.example"));
    }

    #[test]
    fn fatal_header_far_from_the_process_line_does_not_match() {
        let mut log = String::from("E AndroidRuntime: FATAL EXCEPTION: main\n");
        for _ in 0..10 {
            log.push_str("I noise: unrelated\n");
        }
        log.push_str("I Something: Process: com.example started\n");
        assert!(!logcat_has_fatal_for_pkg(&log, "com.example"));
    }

    #[test]
    fn linkage_errors_are_reported() {
        let log = "W System.err: java.lang.NoSuchMethodError: No virtual method foo()V\n\
                   I App: fine\n\
                   E App: java.lang.NoClassDefFoundError: Failed resolution of: Lx/Y;\n";
        let got = linkage_errors(log);
        assert_eq!(got.len(), 2);
        assert!(got[0].contains("NoSuchMethodError"));
        assert!(got[1].contains("NoClassDefFoundError"));
    }

    #[test]
    fn art_verifier_rejections_are_not_linkage_errors() {
        let log = "I art: Rejecting re-init on previously-failed class java.lang.Class<x.Y>: \
                   java.lang.NoClassDefFoundError: Failed resolution of: Lx/Z;\n";
        assert!(linkage_errors(log).is_empty());
    }

    #[test]
    fn a_clean_app_log_has_no_linkage_errors() {
        assert!(linkage_errors("I App: started\nD App: drew\n").is_empty());
    }

    #[test]
    fn crash_buffer_ignores_a_longer_package_with_the_same_prefix() {
        let crash = "E AndroidRuntime: Process: com.example.sub, PID: 1234\n";
        assert!(!crash_buffer_has_pkg(crash, "com.example"));
    }

    #[test]
    fn crash_buffer_matches_a_secondary_process() {
        let crash = "E AndroidRuntime: Process: com.example:sync, PID: 1234\n";
        assert!(crash_buffer_has_pkg(crash, "com.example"));
    }

    #[test]
    fn crash_buffer_matches_a_native_crash() {
        let crash = "F DEBUG   : pid: 4321, tid: 4321, name: main  >>> com.example <<<\n";
        assert!(crash_buffer_has_pkg(crash, "com.example"));
        let other = "F DEBUG   : pid: 1, tid: 1, name: main  >>> com.example.sub <<<\n";
        assert!(!crash_buffer_has_pkg(other, "com.example"));
    }

    #[test]
    fn process_names_match_the_package_exactly() {
        assert!(process_name_matches("com.example", "com.example"));
        assert!(process_name_matches("com.example:remote", "com.example"));
        assert!(!process_name_matches("com.example.sub", "com.example"));
        assert!(!process_name_matches("com.examplesub", "com.example"));
        assert!(!process_name_matches("com.exam", "com.example"));
        assert!(!process_name_matches("", "com.example"));
    }

    #[test]
    fn fatal_in_main_log_ignores_a_longer_package() {
        let log = "E AndroidRuntime: FATAL EXCEPTION: main\n\
                   E AndroidRuntime: Process: com.example.sub, PID: 1\n";
        assert!(!logcat_has_fatal_for_pkg(log, "com.example"));
        let log = "E AndroidRuntime: FATAL EXCEPTION: main\n\
                   E AndroidRuntime: Process: com.example:worker, PID: 1\n";
        assert!(logcat_has_fatal_for_pkg(log, "com.example"));
    }

    const PS: &str = "  PID NAME
    1 init
 4321 com.example
 4400 com.example:sync
 4500 com.example.sub
 4600 com.other
";

    #[test]
    fn app_pids_include_every_process_of_the_package_only() {
        assert_eq!(parse_app_pids(PS, "com.example"), vec!["4321", "4400"]);
        assert_eq!(parse_app_pids(PS, "com.example.sub"), vec!["4500"]);
        assert!(parse_app_pids(PS, "com.missing").is_empty());
        assert!(parse_app_pids("", "com.example").is_empty());
    }

    #[test]
    fn main_pid_is_the_process_named_exactly_the_package() {
        assert_eq!(parse_main_pid(PS, "com.example").as_deref(), Some("4321"));
        let only_secondary = "  PID NAME\n 4400 com.example:sync\n";
        assert_eq!(parse_main_pid(only_secondary, "com.example"), None);
    }

    #[test]
    fn watch_keeps_going_while_the_app_is_up() {
        assert_eq!(
            judge_watch("", "I App: fine\n", PS, "com.example", "4321"),
            WatchVerdict::Running
        );
    }

    #[test]
    fn watch_fails_on_a_crash_late_in_the_window() {
        // The first polls are clean; the crash lands seconds after the first
        // frame, while the old process is still listed by ps.
        let late = "E AndroidRuntime: FATAL EXCEPTION: main\n\
                    E AndroidRuntime: Process: com.example, PID: 4321\n\
                    E AndroidRuntime: java.lang.IllegalStateException: late\n";
        match judge_watch("", late, PS, "com.example", "4321") {
            WatchVerdict::Crashed(r) => assert!(r.contains("IllegalStateException: late")),
            v => panic!("{v:?}"),
        }
        let crash_buf = "E AndroidRuntime: Process: com.example, PID: 4321\n";
        assert!(matches!(
            judge_watch(crash_buf, "", PS, "com.example", "4321"),
            WatchVerdict::Crashed(_)
        ));
    }

    #[test]
    fn watch_fails_when_a_secondary_process_crashes() {
        let crash_buf = "E AndroidRuntime: Process: com.example:sync, PID: 4400\n";
        assert!(matches!(
            judge_watch(crash_buf, "", PS, "com.example", "4321"),
            WatchVerdict::Crashed(_)
        ));
    }

    #[test]
    fn watch_ignores_a_crash_in_another_package_with_the_same_prefix() {
        let crash_buf = "E AndroidRuntime: Process: com.example.sub, PID: 4500\n";
        assert_eq!(
            judge_watch(crash_buf, "", PS, "com.example", "4321"),
            WatchVerdict::Running
        );
    }

    #[test]
    fn watch_fails_when_the_process_is_gone_without_a_report() {
        let ps = "  PID NAME\n 4600 com.other\n";
        assert_eq!(
            judge_watch("", "", ps, "com.example", "4321"),
            WatchVerdict::Gone
        );
    }

    #[test]
    fn watch_fails_when_the_app_was_restarted() {
        let ps = "  PID NAME\n 5000 com.example\n";
        assert_eq!(
            judge_watch("", "", ps, "com.example", "4321"),
            WatchVerdict::Restarted {
                was: "4321".into(),
                now: "5000".into()
            }
        );
    }
}
