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

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

const TOOLS: &[&str] = &[
    "git",
    "git-lfs",
    "gh",
    "curl",
    "jq",
    "python3",
    "node",
    "npm",
    "npx",
    "shellcheck",
    "unzip",
    "zip",
    "xz",
    "zstd",
    "gcc",
    "g++",
    "make",
    "tar",
    "gpg",
];

fn check(desc: &str, ok: bool, fail: &mut bool) {
    if ok {
        println!("  ok: {}", desc);
    } else {
        eprintln!("  FAIL: {}", desc);
        *fail = true;
    }
}

fn run_ok(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn run_ok_env(cmd: &str, args: &[&str], key: &str, val: &str) -> bool {
    Command::new(cmd)
        .args(args)
        .env(key, val)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn cmd_output(cmd: &str, args: &[&str]) -> Option<String> {
    Command::new(cmd)
        .args(args)
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

pub fn read_version_id(path: &str) -> String {
    let contents = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return String::new(),
    };
    for line in contents.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("VERSION_ID=") {
            let val = rest.trim_matches('"').trim_matches('\'');
            return val.to_string();
        }
    }
    String::new()
}

fn get_id_string() -> String {
    let un = cmd_output("id", &["-un"]).unwrap_or_default();
    let uid = cmd_output("id", &["-u"]).unwrap_or_default();
    format!("{}:{}", un, uid)
}

fn command_exists(name: &str) -> bool {
    let path_var = std::env::var("PATH").unwrap_or_default();
    for dir in path_var.split(':') {
        if dir.is_empty() {
            continue;
        }
        let p = Path::new(dir).join(name);
        if p.is_file() {
            if let Ok(m) = p.metadata() {
                if m.permissions().mode() & 0o111 != 0 {
                    return true;
                }
            }
        }
    }
    false
}

fn env_or_default(key: &str, default: &str) -> String {
    match std::env::var(key) {
        Ok(v) if !v.is_empty() => v,
        _ => default.to_string(),
    }
}

pub fn run() -> i32 {
    let mut fail = false;

    let os_release_path = env_or_default("OS_RELEASE_PATH", "/etc/os-release");
    let runner_home = env_or_default("RUNNER_HOME", "/home/runner");
    let bazel_version = env_or_default("BAZEL_VERSION", "9.3.2");
    let rust_version = env_or_default("RUST_VERSION", "1.98.1");

    let vid = read_version_id(&os_release_path);
    check(&format!("test {} = 26.04", vid), vid == "26.04", &mut fail);

    let id_str = get_id_string();
    check(
        &format!("test {} = runner:1001", id_str),
        id_str == "runner:1001",
        &mut fail,
    );

    check("sudo -n true", run_ok("sudo", &["-n", "true"]), &mut fail);
    check(
        "sudo -n dpkg --version",
        run_ok("sudo", &["-n", "dpkg", "--version"]),
        &mut fail,
    );

    for tool in TOOLS {
        check(
            &format!("command -v {}", tool),
            command_exists(tool),
            &mut fail,
        );
    }

    let run_sh = format!("{}/run.sh", runner_home);
    check(
        &format!("test -x {}/run.sh", runner_home),
        is_executable(&run_sh),
        &mut fail,
    );

    let listener = format!("{}/bin/Runner.Listener", runner_home);
    check(
        &format!("{}/bin/Runner.Listener --version", runner_home),
        run_ok(&listener, &["--version"]),
        &mut fail,
    );

    check("command -v bazel", command_exists("bazel"), &mut fail);
    check("command -v bazelisk", command_exists("bazelisk"), &mut fail);

    check(
        &format!("env USE_BAZEL_VERSION={} bazel --version", bazel_version),
        run_ok_env("bazel", &["--version"], "USE_BAZEL_VERSION", &bazel_version),
        &mut fail,
    );

    // build-ci-tool compiles tools/ci with this rustc; with none it falls
    // back to an unpinned apt install (#4183).
    let rustc = cmd_output("rustc", &["--version"]).unwrap_or_default();
    check(
        &format!("rustc --version = rustc {} (got '{}')", rust_version, rustc),
        rustc_version_is(&rustc, &rust_version),
        &mut fail,
    );

    // MODULE.bazel resolves @androidsdk from $ANDROID_HOME; the //... sweep
    // fails analysis on a runner without it.
    let android_home = env_or_default("ANDROID_HOME", "");
    let problems = android_sdk_problems(&android_home);
    check(
        &format!(
            "ANDROID_HOME={} has platform {} and build-tools {}{}",
            android_home,
            ANDROID_PLATFORM,
            ANDROID_BUILD_TOOLS,
            if problems.is_empty() {
                String::new()
            } else {
                format!(" (missing: {})", problems.join(", "))
            }
        ),
        problems.is_empty(),
        &mut fail,
    );

    if !fail {
        println!("parity: OK");
        0
    } else {
        eprintln!("parity: FAILED");
        1
    }
}

/// The compile SDK MODULE.bazel pins. Keep in step with it and the Dockerfile.
const ANDROID_PLATFORM: &str = "android-37.2";
const ANDROID_BUILD_TOOLS: &str = "37.0.0";

/// What an Android SDK at `home` lacks for the repo's Android targets. An empty
/// `home` (ANDROID_HOME unset) lacks everything.
pub fn android_sdk_problems(home: &str) -> Vec<String> {
    if home.is_empty() {
        return vec!["ANDROID_HOME is not set".to_string()];
    }
    let root = Path::new(home);
    [
        format!("platforms/{}/android.jar", ANDROID_PLATFORM),
        format!("build-tools/{}/aapt2", ANDROID_BUILD_TOOLS),
        "platform-tools/adb".to_string(),
    ]
    .into_iter()
    .filter(|rel| !root.join(rel).is_file())
    .collect()
}

/// `rustc --version` prints `rustc 1.75.0 (82e1608df 2023-12-21)`.
pub fn rustc_version_is(output: &str, version: &str) -> bool {
    output.split_whitespace().take(2).eq(["rustc", version])
}

fn is_executable(path: &str) -> bool {
    let p = Path::new(path);
    if !p.is_file() {
        return false;
    }
    match p.metadata() {
        Ok(m) => m.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A folder for one test, never shared: the process id and a per-call
    /// counter keep copies of a test that run at once (Bazel's
    /// --runs_per_test, or two test threads) out of each other's files.
    fn scratch_dir(name: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::var_os("TEST_TMPDIR")
            .filter(|dir| !dir.is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        base.join(format!("{name}-{}-{n}", std::process::id()))
    }

    #[test]
    fn android_sdk_unset_is_a_problem() {
        assert_eq!(android_sdk_problems(""), vec!["ANDROID_HOME is not set"]);
    }

    #[test]
    fn android_sdk_missing_pieces_are_named() {
        let dir = scratch_dir("parity_test_sdk_partial");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("platforms/android-37.2")).unwrap();
        fs::write(dir.join("platforms/android-37.2/android.jar"), "").unwrap();
        let p = android_sdk_problems(dir.to_str().unwrap());
        assert_eq!(
            p,
            vec!["build-tools/37.0.0/aapt2", "platform-tools/adb"],
            "{p:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn android_sdk_complete_has_no_problems() {
        let dir = scratch_dir("parity_test_sdk_full");
        let _ = fs::remove_dir_all(&dir);
        for f in [
            "platforms/android-37.2/android.jar",
            "build-tools/37.0.0/aapt2",
            "platform-tools/adb",
        ] {
            fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
            fs::write(dir.join(f), "").unwrap();
        }
        assert!(android_sdk_problems(dir.to_str().unwrap()).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_rustc_version_is() {
        assert!(rustc_version_is(
            "rustc 1.75.0 (82e1608df 2023-12-21)",
            "1.75.0"
        ));
        assert!(!rustc_version_is("rustc 1.75.01 (x)", "1.75.0"));
        assert!(!rustc_version_is(
            "rustc 1.83.0 (90b35a623 2024-11-26)",
            "1.75.0"
        ));
        assert!(!rustc_version_is("", "1.75.0"));
    }

    #[test]
    fn test_read_version_id_standard() {
        let dir = scratch_dir("parity_test_vid");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("os-release");
        let mut f = fs::File::create(&path).unwrap();
        writeln!(f, "NAME=\"Ubuntu\"").unwrap();
        writeln!(f, "VERSION_ID=\"26.04\"").unwrap();
        writeln!(f, "ID=ubuntu").unwrap();
        drop(f);
        assert_eq!(read_version_id(path.to_str().unwrap()), "26.04");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_read_version_id_unquoted() {
        let dir = scratch_dir("parity_test_vid_unq");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("os-release");
        let mut f = fs::File::create(&path).unwrap();
        writeln!(f, "VERSION_ID=24.04").unwrap();
        drop(f);
        assert_eq!(read_version_id(path.to_str().unwrap()), "24.04");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_read_version_id_missing_file() {
        assert_eq!(read_version_id("/nonexistent/os-release"), "");
    }

    #[test]
    fn test_read_version_id_no_field() {
        let dir = scratch_dir("parity_test_vid_nof");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("os-release");
        let mut f = fs::File::create(&path).unwrap();
        writeln!(f, "NAME=\"Ubuntu\"").unwrap();
        writeln!(f, "ID=ubuntu").unwrap();
        drop(f);
        assert_eq!(read_version_id(path.to_str().unwrap()), "");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_command_exists_finds_sh() {
        assert!(command_exists("sh"));
    }

    #[test]
    fn test_command_exists_missing() {
        assert!(!command_exists("__nonexistent_tool_12345__"));
    }

    #[test]
    fn test_is_executable_true() {
        let dir = scratch_dir("parity_test_exec");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("mybin");
        fs::write(&path, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(is_executable(path.to_str().unwrap()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_is_executable_false_no_x() {
        let dir = scratch_dir("parity_test_noexec");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("mybin");
        fs::write(&path, "data\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!is_executable(path.to_str().unwrap()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_is_executable_false_missing() {
        assert!(!is_executable("/nonexistent/file"));
    }

    /// The runner compiles CI tools with the Dockerfile's rustc
    /// (.github/actions/build-ci-tool), so it must be the Bazel Rust toolchain
    /// MODULE.bazel pins. When they drifted (1.75 vs 1.98.1, #6912), a tool
    /// using newer std built in PR checks and failed only in the merge queue.
    #[test]
    fn dockerfile_rust_matches_module_bazel_toolchain() {
        let read = |candidates: [&str; 2]| {
            let p = candidates
                .into_iter()
                .find(|p| Path::new(p).is_file())
                .unwrap_or_else(|| panic!("{candidates:?} must be present in test data"));
            fs::read_to_string(p).unwrap()
        };
        let df = read(["tools/ci-runner/Dockerfile", "Dockerfile"]);
        let module = read(["MODULE.bazel", "../MODULE.bazel"]);
        let docker_rust = df
            .lines()
            .find_map(|l| l.trim().strip_prefix("ARG RUST_VERSION="))
            .expect("missing ARG RUST_VERSION in Dockerfile")
            .trim()
            .to_string();
        let toolchain = module
            .split("rust.toolchain(")
            .nth(1)
            .expect("no rust.toolchain( in MODULE.bazel");
        let versions = toolchain
            .split("versions = [")
            .nth(1)
            .and_then(|s| s.split(']').next())
            .expect("no versions = [...] in rust.toolchain");
        let bazel_rust: Vec<&str> = versions
            .split(',')
            .map(|v| v.trim().trim_matches('"'))
            .filter(|v| !v.is_empty())
            .collect();
        assert!(
            bazel_rust.contains(&docker_rust.as_str()),
            "Dockerfile ARG RUST_VERSION={docker_rust} is not the Bazel Rust toolchain \
             {bazel_rust:?} from MODULE.bazel; bump it (and RUST_SHA256) to match"
        );
    }

    #[test]
    fn dockerfile_pins_stable_android_sdk_archives_by_sha256() {
        let df_path = ["tools/ci-runner/Dockerfile", "Dockerfile"]
            .into_iter()
            .find(|p| Path::new(p).is_file())
            .expect("Dockerfile must be present in test data");
        let df = fs::read_to_string(df_path).unwrap();
        let mut args = std::collections::HashMap::new();
        for line in df.lines() {
            if let Some(rest) = line.trim().strip_prefix("ARG ") {
                if let Some((k, v)) = rest.split_once('=') {
                    args.insert(k.trim().to_string(), v.trim().to_string());
                }
            }
        }
        for sha_key in [
            "ANDROID_PLATFORM_SHA256",
            "ANDROID_BUILD_TOOLS_SHA256",
            "ANDROID_PLATFORM_TOOLS_SHA256",
        ] {
            let val = args
                .get(sha_key)
                .unwrap_or_else(|| panic!("missing ARG {sha_key} in Dockerfile"));
            assert!(
                val.len() == 64 && val.chars().all(|c| c.is_ascii_hexdigit()),
                "ARG {sha_key} must be a 64-char hex SHA-256, got {val:?}"
            );
        }
        // r37.0.2 and r37.0.3 are channel-2 (preview/canary) in Google's
        // repository2-3.xml; Google deletes channel-2 zips when the next preview
        // lands, breaking image builds with 404.
        let pt_zip = args
            .get("ANDROID_PLATFORM_TOOLS_ZIP")
            .expect("missing ARG ANDROID_PLATFORM_TOOLS_ZIP");
        assert_eq!(
            pt_zip, "platform-tools_r37.0.1-linux.zip",
            "ANDROID_PLATFORM_TOOLS_ZIP must be pinned to the channel-0 stable release"
        );
    }
}
