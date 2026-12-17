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

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn tag_from_env(val: Option<String>) -> String {
    match val {
        Some(v) if !v.is_empty() => v,
        _ => "vitruvian-tabs-extension-dev-latest".to_string(),
    }
}

pub fn build_info_json(sha: &str, built_at: &str, version: &str) -> String {
    format!(
        "{{\"commit\":\"{}\",\"builtAt\":\"{}\",\"version\":\"{}\"}}\n",
        sha, built_at, version
    )
}

pub fn chrome_zip_bazel_bin_path() -> &'static str {
    "bazel-bin/apps/suites/vitruvian-tabs/extension/vitruvian-tabs-extension-chrome.zip"
}

pub fn chrome_zip_bazel_target() -> &'static str {
    "//apps/suites/vitruvian-tabs/extension:chrome_zip"
}

/// Looks up one environment variable by name.
///
/// Rust runs a crate's tests as threads of one process, and the environment
/// belongs to the whole process, so a test that set real variables could
/// change what another test running at the same time sees. [`run`] passes
/// [`process_env`]; tests pass their own map to [`run_with_env`].
pub type EnvLookup<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The real process environment, for [`run`].
pub fn process_env(key: &str) -> Option<String> {
    env::var(key).ok()
}

/// A command for `program`, found on (and run with) the `PATH` that `env`
/// gives. For the real environment that is the inherited `PATH` anyway; a
/// test uses it to put stub tools first without touching its own `PATH`.
fn tool(program: &str, env: EnvLookup) -> Command {
    let mut cmd = Command::new(program);
    if let Some(path) = env("PATH") {
        cmd.env("PATH", path);
    }
    cmd
}

/// A [`tool`] that runs in `dir`.
fn tool_in(program: &str, dir: &Path, env: EnvLookup) -> Command {
    let mut cmd = tool(program, env);
    cmd.current_dir(dir);
    cmd
}

fn non_empty(env: EnvLookup, key: &str) -> Option<String> {
    env(key).filter(|v| !v.is_empty())
}

fn resolve_root(env: EnvLookup) -> PathBuf {
    if let Some(bwd) = non_empty(env, "BUILD_WORKSPACE_DIRECTORY") {
        return PathBuf::from(bwd);
    }
    if let Ok(out) = tool("git", env)
        .args(["rev-parse", "--show-toplevel"])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return PathBuf::from(s);
            }
        }
    }
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn resolve_sha(root: &Path, env: EnvLookup) -> String {
    if let Some(sha) = non_empty(env, "GITHUB_SHA") {
        return sha;
    }
    let out = tool_in("git", root, env)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("git rev-parse HEAD");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn utc_now(env: EnvLookup) -> String {
    let out = tool("date", env)
        .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .expect("date -u");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn resolve_work(root: &Path, env: EnvLookup) -> PathBuf {
    if let Some(rt) = non_empty(env, "RUNNER_TEMP") {
        // A relative RUNNER_TEMP means relative to the workspace root, which
        // is where this used to `cd` before reading it.
        return root.join(rt);
    }
    let out = tool_in("mktemp", root, env)
        .arg("-d")
        .output()
        .expect("mktemp -d");
    root.join(String::from_utf8_lossy(&out.stdout).trim())
}

fn cmd_ok(cmd: &mut Command) -> bool {
    match cmd.status() {
        Ok(s) => s.success(),
        Err(_) => false,
    }
}

fn cmd_stdout(cmd: &mut Command) -> String {
    match cmd.output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        Err(_) => String::new(),
    }
}

pub fn run(args: &[String]) -> i32 {
    run_with_env(args, &process_env)
}

/// [`run`], reading environment variables through `env` instead of the
/// process environment.
///
/// It never changes the process's working directory either: each tool is
/// started in the directory it needs (the workspace root, or the work
/// directory for `zip`), which is what the old `cd`s did.
pub fn run_with_env(_args: &[String], env: EnvLookup) -> i32 {
    let root = resolve_root(env);
    if !root.is_dir() {
        eprintln!("publish-dev-latest: cannot cd to {}", root.display());
        return 1;
    }

    let tag = tag_from_env(env("TAG"));
    let work = resolve_work(&root, env);
    let sha = resolve_sha(&root, env);

    let bb_key = env("BUILDBUDDY_API_KEY").unwrap_or_default();
    let target = chrome_zip_bazel_target();

    let bazel_ok = if !bb_key.is_empty() {
        cmd_ok(tool_in("bazel", &root, env).args([
            "build",
            "--config=remotecache-ci",
            &format!("--remote_header=x-buildbuddy-api-key={}", bb_key),
            target,
        ]))
    } else {
        eprintln!("publish-dev-latest: no BUILDBUDDY_API_KEY — building locally");
        cmd_ok(tool_in("bazel", &root, env).args(["build", target]))
    };
    if !bazel_ok {
        eprintln!("publish-dev-latest: bazel build failed");
        return 1;
    }

    let src_zip = root.join(chrome_zip_bazel_bin_path());
    let dst_zip = work.join("vitruvian-tabs-extension-chrome.zip");
    if fs::copy(&src_zip, &dst_zip).is_err() {
        eprintln!(
            "publish-dev-latest: cannot copy {} to {}",
            chrome_zip_bazel_bin_path(),
            dst_zip.display()
        );
        return 1;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&dst_zip, fs::Permissions::from_mode(0o644));
    }

    let version = cmd_stdout(tool_in("node", &root, env).args([
        "-p",
        "require('./apps/suites/vitruvian-tabs/extension/package.json').version",
    ]));
    if version.is_empty() {
        eprintln!("publish-dev-latest: cannot read version from package.json");
        return 1;
    }

    let built_at = utc_now(env);

    if !work.is_dir() {
        eprintln!("publish-dev-latest: cannot cd to {}", work.display());
        return 1;
    }

    let info = build_info_json(&sha, &built_at, &version);
    let info_file = work.join("build-info.json");
    if fs::write(&info_file, &info).is_err() {
        eprintln!("publish-dev-latest: cannot write build-info.json");
        return 1;
    }

    if !cmd_ok(tool_in("zip", &work, env).args([
        "-q",
        "vitruvian-tabs-extension-chrome.zip",
        "build-info.json",
    ])) {
        eprintln!("publish-dev-latest: zip update failed");
        return 1;
    }

    let gh = || tool_in("gh", &root, env);

    if !cmd_ok(gh().args(["release", "view", &tag])) {
        if !cmd_ok(gh().args([
            "release",
            "create",
            &tag,
            "--prerelease",
            "--title",
            "vitruvian-tabs-extension dev-latest (rolling)",
            "--notes",
            "Rolling dev bundle; assets overwritten on every main commit.",
        ])) {
            eprintln!("publish-dev-latest: gh release create failed");
            return 1;
        }
    }

    let zip_path = dst_zip.to_string_lossy().to_string();
    let info_path = info_file.to_string_lossy().to_string();

    if !cmd_ok(gh().args([
        "release",
        "upload",
        &tag,
        &zip_path,
        &info_path,
        "--clobber",
    ])) {
        eprintln!("publish-dev-latest: gh release upload failed");
        return 1;
    }

    let notes = format!("commit: {} — built {}", sha, built_at);
    if !cmd_ok(gh().args(["release", "edit", &tag, "--notes", &notes])) {
        eprintln!("publish-dev-latest: gh release edit failed");
        return 1;
    }

    0
}
