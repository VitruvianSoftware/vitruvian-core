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

//! The real `vrelay run` binary told to stop (SIGTERM), with a stand-in
//! desktop-commander that will not leave: the stop budget is enforced by
//! `main.rs`'s own wiring, and when it runs out desktop-commander's process
//! group is killed before vrelay exits.
//!
//! Safe by construction: scratch HOME, state, log and secrets folders
//! (`VRELAY_SECRETS=file`, so no Keychain), an emptied environment, and a
//! desktop-commander that is a shell script (`testdata/fake_mcp.sh`, found
//! through `bridge.json` in the scratch HOME). The real one is never started.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn runfile(rel: &str) -> PathBuf {
    let base = std::env::var_os("TEST_SRCDIR")
        .or_else(|| std::env::var_os("RUNFILES_DIR"))
        .expect("run under bazel test");
    PathBuf::from(base).join("_main").join(rel)
}

struct Rig {
    root: PathBuf,
    dc_dir: PathBuf,
    vrelay: PathBuf,
}

fn rig(name: &str, lingers: bool) -> Rig {
    let root = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("vrelay-stop-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dc_dir = root.join("dc");
    let home = root.join("home");
    std::fs::create_dir_all(&dc_dir).unwrap();
    std::fs::create_dir_all(home.join(".local/share/vrelay")).unwrap();
    if lingers {
        // The stand-in ignores SIGTERM and does not leave when its stdin
        // closes, so a graceful stop takes its full 4 s and then a kill.
        std::fs::write(dc_dir.join("stubborn"), "").unwrap();
    }
    let fake = runfile("apps/suites/vitruvian-relay/connector/fake_mcp");
    assert!(fake.exists(), "no {}", fake.display());
    std::fs::write(
        home.join(".local/share/vrelay/bridge.json"),
        format!(
            "{{\"node\": {:?}, \"entry\": {:?}}}",
            fake.display().to_string(),
            dc_dir.display().to_string()
        ),
    )
    .unwrap();
    let vrelay = runfile("apps/suites/vitruvian-relay/connector/vrelay");
    assert!(vrelay.exists(), "no {}", vrelay.display());
    Rig {
        root,
        dc_dir,
        vrelay,
    }
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

fn until(what: &str, secs: u64, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("timed out waiting for {what}");
}

struct Outcome {
    code: Option<i32>,
    took: Duration,
    stderr: String,
    dc_pid: i32,
}

/// Starts `vrelay run`, waits until it is up (its desktop-commander started,
/// its status written), sends SIGTERM and waits for it to exit.
fn stop_it(r: &Rig, budget_ms: Option<&str>) -> Outcome {
    let home = r.root.join("home");
    let err = std::fs::File::create(r.root.join("stderr")).unwrap();
    let mut cmd = Command::new(&r.vrelay);
    cmd.arg("run")
        .env_clear()
        .env("HOME", &home)
        .env("VRELAY_HOME", r.root.join("state"))
        .env("VRELAY_LOG_DIR", r.root.join("logs"))
        .env("VRELAY_SECRETS", "file")
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(err);
    if let Some(ms) = budget_ms {
        cmd.env("VRELAY_STOP_BUDGET_MS", ms);
    }
    let mut child = cmd.spawn().expect("start vrelay");
    let pid_file = r.dc_dir.join("fake.pid");
    until("the stand-in desktop-commander to start", 60, || {
        pid_file.exists()
            && std::fs::read_to_string(&pid_file).is_ok_and(|t| t.trim().parse::<i32>().is_ok())
    });
    until(
        "vrelay to write its status (it is listening for SIGTERM)",
        60,
        || r.root.join("state/status.json").exists(),
    );
    let dc_pid: i32 = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let began = Instant::now();
    // SAFETY: a signal to the child we started.
    assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGTERM) }, 0);
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if began.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            cleanup(dc_pid);
            panic!("vrelay did not stop");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let took = began.elapsed();
    let stderr = std::fs::read_to_string(r.root.join("stderr")).unwrap_or_default();
    use std::os::unix::process::ExitStatusExt;
    Outcome {
        code: status.code().or_else(|| status.signal().map(|s| 128 + s)),
        took,
        stderr,
        dc_pid,
    }
}

/// Whatever a failed test leaves: never an orphan.
fn cleanup(dc_pid: i32) {
    // SAFETY: the stand-in's own group (it is its leader), then itself.
    unsafe {
        libc::kill(-dc_pid, libc::SIGKILL);
        libc::kill(dc_pid, libc::SIGKILL);
    }
}

fn gone(pid: i32, secs: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

#[test]
fn a_stop_over_budget_kills_desktop_commander_and_exits_at_the_deadline() {
    let r = rig("over-budget", true);
    // A graceful stop of this stand-in takes about 4 s (a 2 s wait for it to
    // leave, SIGTERM, 2 s more, SIGKILL). The budget here is 700 ms.
    let out = stop_it(&r, Some("700"));
    let orphaned = !gone(out.dc_pid, 5);
    cleanup(out.dc_pid);
    assert_eq!(out.code, Some(1), "{}", out.stderr);
    assert!(
        out.stderr.contains("stopping took longer than"),
        "{}",
        out.stderr
    );
    assert!(
        out.took >= Duration::from_millis(600),
        "{:?}: it did not wait for its budget",
        out.took
    );
    // No tight upper bound on the time: a busy machine can stall this process
    // for seconds. What shows the deadline was enforced is how it ended: a
    // graceful stop of this stand-in ends with exit 0 and no message (it takes
    // 4 s of waiting, so it cannot beat a 700 ms budget unless the budget is
    // ignored), and only the watchdog exits 1 and says so, having killed the
    // stand-in. The bound here only catches a hang.
    assert!(
        out.took < Duration::from_secs(30),
        "{:?}: it did not stop",
        out.took
    );
    assert!(
        !orphaned,
        "desktop-commander (pid {}) was left running",
        out.dc_pid
    );
}

#[test]
fn a_stop_inside_the_budget_is_graceful_and_the_watchdog_stays_quiet() {
    let r = rig("in-budget", false);
    let out = stop_it(&r, None);
    let orphaned = !gone(out.dc_pid, 5);
    cleanup(out.dc_pid);
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    assert!(!out.stderr.contains("took longer"), "{}", out.stderr);
    assert!(out.took < Duration::from_secs(30), "{:?}", out.took);
    assert!(
        !orphaned,
        "desktop-commander (pid {}) outlived vrelay",
        out.dc_pid
    );
}
