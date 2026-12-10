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

//! `//tools/colab`: Bazel-wrapped entrypoint for Google Colab authentication,
//! ed25519 SSH key setup, session cleanup, and offline/live verification of
//! Vitruvian Scribe and Vitruvian Speaker Colab GPU workflows.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

pub const USAGE: &str = "\
usage: bazel run //tools/colab -- <command> [options]

commands:
  status                         Check colab CLI, OAuth login, SSH key, and installed tools
  login [--auth oauth2|adc]      Sign in interactively via Google OAuth and show compute balance
  logout                         Clear local Colab OAuth2 token
  usage [--auth oauth2|adc]      Show compute-unit balance and usage rate
  setup-ssh [--force] [--dry-run]
                                 Ensure an ed25519 or ECDSA SSH public key exists for tunnels
  sessions                       List active Colab runtimes
  stop <name> | --all            Terminate a Colab runtime (or all runtimes)
  verify [--live] [--gpu TIER] [--audio PATH]
                                 Run offline smoke checks (default) or --live GPU E2E tests";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthMode {
    OAuth2,
    Adc,
}

impl AuthMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            AuthMode::OAuth2 => "oauth2",
            AuthMode::Adc => "adc",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StopTarget {
    All,
    Session(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cmd {
    Help,
    Status,
    Login {
        auth: AuthMode,
    },
    Logout,
    Usage {
        auth: AuthMode,
    },
    SetupSsh {
        force: bool,
        dry_run: bool,
    },
    Sessions,
    Stop(StopTarget),
    Verify {
        live: bool,
        gpu: String,
        audio: Option<PathBuf>,
    },
}

#[derive(Clone, Debug)]
pub struct Env {
    pub home: PathBuf,
    pub path: String,
    pub colab_bin_override: Option<PathBuf>,
    pub tools_dir_override: Option<PathBuf>,
}

impl Env {
    pub fn from_process() -> Self {
        let home = std::env::var_os("HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));
        let path = std::env::var("PATH").unwrap_or_default();
        let colab_bin_override = std::env::var_os("VITRUVIAN_COLAB_BIN")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let tools_dir_override = std::env::var_os("VITRUVIAN_TOOLS_DIR")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        Env {
            home,
            path,
            colab_bin_override,
            tools_dir_override,
        }
    }

    pub fn tools_root(&self) -> PathBuf {
        if let Some(ref dir) = self.tools_dir_override {
            return dir.clone();
        }
        self.home
            .join("Library/Application Support/com.vitruviansoftware.vitruvian/Tools")
    }

    pub fn scribe_tool_path(&self) -> PathBuf {
        self.tools_root().join("dev.vitruvian.scribe/bin/tool")
    }

    pub fn speaker_tool_path(&self) -> PathBuf {
        self.tools_root().join("dev.vitruvian.speaker/bin/tool")
    }
}

pub fn parse_args(args: &[String]) -> Result<Cmd, String> {
    let Some(first) = args.first() else {
        return Ok(Cmd::Help);
    };
    let rest = &args[1..];
    match first.as_str() {
        "-h" | "--help" | "help" => Ok(Cmd::Help),
        "status" => {
            reject_extra(rest, "status")?;
            Ok(Cmd::Status)
        }
        "login" | "auth" => Ok(Cmd::Login {
            auth: parse_auth_args(rest, first)?,
        }),
        "usage" => Ok(Cmd::Usage {
            auth: parse_auth_args(rest, "usage")?,
        }),
        "logout" => {
            reject_extra(rest, "logout")?;
            Ok(Cmd::Logout)
        }
        "sessions" => {
            reject_extra(rest, "sessions")?;
            Ok(Cmd::Sessions)
        }
        "setup-ssh" => parse_setup_ssh(rest),
        "stop" => parse_stop(rest),
        "verify" => parse_verify(rest),
        other => Err(format!("unknown command '{other}'\n{USAGE}")),
    }
}

fn reject_extra(rest: &[String], name: &str) -> Result<(), String> {
    if let Some(arg) = rest.first() {
        return Err(format!("'{name}' does not take argument '{arg}'\n{USAGE}"));
    }
    Ok(())
}

fn parse_auth_args(rest: &[String], cmd_name: &str) -> Result<AuthMode, String> {
    let mut auth = AuthMode::OAuth2;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--auth" => {
                let Some(val) = rest.get(i + 1) else {
                    return Err(format!("--auth requires 'oauth2' or 'adc' in '{cmd_name}'"));
                };
                auth = parse_auth_mode(val)?;
                i += 2;
            }
            arg if arg.starts_with("--auth=") => {
                let val = &arg["--auth=".len()..];
                auth = parse_auth_mode(val)?;
                i += 1;
            }
            other => {
                return Err(format!(
                    "unexpected argument '{other}' for '{cmd_name}'\n{USAGE}"
                ));
            }
        }
    }
    Ok(auth)
}

fn parse_auth_mode(val: &str) -> Result<AuthMode, String> {
    match val {
        "oauth2" => Ok(AuthMode::OAuth2),
        "adc" => Ok(AuthMode::Adc),
        other => Err(format!(
            "invalid --auth mode '{other}'; expected oauth2 or adc"
        )),
    }
}

fn parse_setup_ssh(rest: &[String]) -> Result<Cmd, String> {
    let mut force = false;
    let mut dry_run = false;
    for arg in rest {
        match arg.as_str() {
            "--force" => force = true,
            "--dry-run" => dry_run = true,
            other => {
                return Err(format!(
                    "unexpected argument '{other}' for 'setup-ssh'\n{USAGE}"
                ));
            }
        }
    }
    Ok(Cmd::SetupSsh { force, dry_run })
}

fn parse_stop(rest: &[String]) -> Result<Cmd, String> {
    match rest {
        [] => Err("stop requires a session name or --all".to_string()),
        [flag] if flag == "--all" => Ok(Cmd::Stop(StopTarget::All)),
        [name] if !name.starts_with('-') && !name.trim().is_empty() => {
            Ok(Cmd::Stop(StopTarget::Session(name.clone())))
        }
        [other] => Err(format!(
            "invalid stop target '{other}'; pass a session name or --all"
        )),
        _ => Err("stop takes exactly one session name or --all".to_string()),
    }
}

fn parse_verify(rest: &[String]) -> Result<Cmd, String> {
    let mut live = false;
    let mut gpu = String::from("L4");
    let mut audio: Option<PathBuf> = None;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--live" => {
                live = true;
                i += 1;
            }
            "--gpu" => {
                let Some(val) = rest.get(i + 1) else {
                    return Err("--gpu requires T4, L4, A100, or H100".to_string());
                };
                gpu = normalize_gpu(val)?;
                i += 2;
            }
            arg if arg.starts_with("--gpu=") => {
                gpu = normalize_gpu(&arg["--gpu=".len()..])?;
                i += 1;
            }
            "--audio" => {
                let Some(val) = rest.get(i + 1) else {
                    return Err("--audio requires a file path".to_string());
                };
                audio = Some(PathBuf::from(val));
                i += 2;
            }
            arg if arg.starts_with("--audio=") => {
                audio = Some(PathBuf::from(&arg["--audio=".len()..]));
                i += 1;
            }
            other => {
                return Err(format!(
                    "unexpected argument '{other}' for 'verify'\n{USAGE}"
                ));
            }
        }
    }
    Ok(Cmd::Verify { live, gpu, audio })
}

fn normalize_gpu(raw: &str) -> Result<String, String> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "T4" => Ok("T4".to_string()),
        "L4" => Ok("L4".to_string()),
        "A100" => Ok("A100".to_string()),
        "H100" => Ok("H100".to_string()),
        other => Err(format!(
            "unsupported GPU tier '{other}'; expected T4, L4, A100, or H100"
        )),
    }
}

pub fn run(args: &[String], env: &Env) -> i32 {
    let cmd = match parse_args(args) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("error: {err}");
            return 2;
        }
    };
    match cmd {
        Cmd::Help => {
            println!("{USAGE}");
            0
        }
        Cmd::Status => cmd_status(env),
        Cmd::Login { auth } | Cmd::Usage { auth } => {
            cmd_interactive_colab(env, &["--auth", auth.as_str(), "usage"])
        }
        Cmd::Logout => cmd_interactive_colab(env, &["logout"]),
        Cmd::Sessions => cmd_interactive_colab(env, &["sessions"]),
        Cmd::Stop(StopTarget::All) => cmd_interactive_colab(env, &["stop", "--all"]),
        Cmd::Stop(StopTarget::Session(name)) => cmd_interactive_colab(env, &["stop", "-s", &name]),
        Cmd::SetupSsh { force, dry_run } => cmd_setup_ssh(env, force, dry_run),
        Cmd::Verify { live, gpu, audio } => cmd_verify(env, live, &gpu, audio.as_deref()),
    }
}

pub fn resolve_colab_bin(env: &Env) -> Result<PathBuf, String> {
    if let Some(ref override_path) = env.colab_bin_override {
        if is_executable_file(override_path) {
            return Ok(override_path.clone());
        }
        return Err(format!(
            "VITRUVIAN_COLAB_BIN points to '{}', which is missing or not executable",
            override_path.display()
        ));
    }
    if let Some(found) = find_on_path("colab", &env.path) {
        return Ok(found);
    }
    let fallbacks = [
        env.home.join(".local/bin/colab"),
        PathBuf::from("/opt/homebrew/bin/colab"),
        PathBuf::from("/usr/local/bin/colab"),
    ];
    for candidate in fallbacks {
        if is_executable_file(&candidate) {
            return Ok(candidate);
        }
    }
    Err(
        "colab CLI not found. Install it first with:\n  bazel run //tools/devtool -- install colab"
            .to_string(),
    )
}

fn find_on_path(bin: &str, path_var: &str) -> Option<PathBuf> {
    for dir in std::env::split_paths(path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(bin);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    meta.is_file() && (meta.permissions().mode() & 0o111) != 0
}

pub fn find_supported_ssh_pubkey(home: &Path) -> Option<PathBuf> {
    let ssh_dir = home.join(".ssh");
    for name in ["id_ed25519.pub", "id_ecdsa.pub"] {
        let candidate = ssh_dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn cmd_interactive_colab(env: &Env, colab_args: &[&str]) -> i32 {
    let bin = match resolve_colab_bin(env) {
        Ok(b) => b,
        Err(msg) => {
            eprintln!("error: {msg}");
            return 2;
        }
    };
    match Command::new(&bin)
        .args(colab_args)
        .env("HOME", &env.home)
        .env("PATH", &env.path)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
    {
        Ok(status) => status.code().unwrap_or(1),
        Err(err) => {
            eprintln!("error running {}: {err}", bin.display());
            2
        }
    }
}

fn cmd_setup_ssh(env: &Env, force: bool, dry_run: bool) -> i32 {
    if !force {
        if let Some(existing) = find_supported_ssh_pubkey(&env.home) {
            println!(
                "OK: supported SSH public key already present at {}",
                existing.display()
            );
            return 0;
        }
    }

    let ssh_dir = env.home.join(".ssh");
    let key_path = ssh_dir.join("id_ed25519");
    let pub_path = ssh_dir.join("id_ed25519.pub");

    if !force && (key_path.exists() || pub_path.exists()) {
        eprintln!(
            "error: {} already exists; re-run with --force to replace it",
            key_path.display()
        );
        return 2;
    }

    let ssh_keygen = find_on_path("ssh-keygen", &env.path)
        .unwrap_or_else(|| PathBuf::from("/usr/bin/ssh-keygen"));

    if dry_run {
        println!("+ mkdir -p -m 700 {}", ssh_dir.display());
        if force {
            println!("+ rm -f {} {}", key_path.display(), pub_path.display());
        }
        println!(
            "+ {} -t ed25519 -N \"\" -f {}",
            ssh_keygen.display(),
            key_path.display()
        );
        return 0;
    }

    if let Err(err) = fs::create_dir_all(&ssh_dir) {
        eprintln!("error creating {}: {err}", ssh_dir.display());
        return 2;
    }
    if let Err(err) = fs::set_permissions(&ssh_dir, fs::Permissions::from_mode(0o700)) {
        eprintln!("error setting permissions on {}: {err}", ssh_dir.display());
        return 2;
    }

    if force {
        let _ = fs::remove_file(&key_path);
        let _ = fs::remove_file(&pub_path);
    }

    let out = Command::new(&ssh_keygen)
        .args(["-t", "ed25519", "-N", ""])
        .arg("-f")
        .arg(&key_path)
        .stdin(Stdio::null())
        .output();

    let out = match out {
        Ok(o) => o,
        Err(err) => {
            eprintln!("error running {}: {err}", ssh_keygen.display());
            return 2;
        }
    };
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        eprintln!("ssh-keygen failed: {}", stderr.trim());
        return 2;
    }

    let pub_content = match fs::read_to_string(&pub_path) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("error reading {}: {err}", pub_path.display());
            return 2;
        }
    };
    if !pub_content.starts_with("ssh-ed25519 ") {
        eprintln!(
            "error: generated key at {} did not start with 'ssh-ed25519 '",
            pub_path.display()
        );
        return 2;
    }

    println!("OK: generated ed25519 SSH key at {}", pub_path.display());
    0
}

#[derive(Debug, PartialEq, Eq)]
struct ReadinessReport {
    colab_bin: Option<PathBuf>,
    colab_version: Option<String>,
    authenticated: bool,
    usage_summary: String,
    ssh_pubkey: Option<PathBuf>,
    scribe_tool: Option<PathBuf>,
    speaker_tool: Option<PathBuf>,
}

impl ReadinessReport {
    fn is_ready(&self) -> bool {
        self.colab_bin.is_some() && self.authenticated && self.ssh_pubkey.is_some()
    }
}

fn gather_readiness(env: &Env) -> ReadinessReport {
    let colab_bin = resolve_colab_bin(env).ok();
    let mut colab_version = None;
    let mut authenticated = false;
    let mut usage_summary = String::from("colab CLI not installed");

    if let Some(ref bin) = colab_bin {
        if let Ok(ver_out) = Command::new(bin)
            .arg("version")
            .env("HOME", &env.home)
            .env("PATH", &env.path)
            .stdin(Stdio::null())
            .output()
        {
            if ver_out.status.success() {
                let text = String::from_utf8_lossy(&ver_out.stdout).trim().to_string();
                if !text.is_empty() {
                    colab_version = Some(text);
                }
            }
        }

        match Command::new(bin)
            .arg("usage")
            .env("HOME", &env.home)
            .env("PATH", &env.path)
            .stdin(Stdio::null())
            .output()
        {
            Ok(out) => {
                let combined = format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                let parsed = parse_usage_output(out.status.success(), &combined);
                authenticated = parsed.0;
                usage_summary = parsed.1;
            }
            Err(err) => {
                usage_summary = format!("failed to run colab usage: {err}");
            }
        }
    }

    let ssh_pubkey = find_supported_ssh_pubkey(&env.home);
    let scribe_tool = Some(env.scribe_tool_path()).filter(|p| is_executable_file(p));
    let speaker_tool = Some(env.speaker_tool_path()).filter(|p| is_executable_file(p));

    ReadinessReport {
        colab_bin,
        colab_version,
        authenticated,
        usage_summary,
        ssh_pubkey,
        scribe_tool,
        speaker_tool,
    }
}

pub fn parse_usage_output(success: bool, output: &str) -> (bool, String) {
    let lower = output.to_ascii_lowercase();
    let needs_login = lower.contains("authorize colab-cli")
        || lower.contains("enter the authorization code")
        || lower.contains("failed to fetch compute-unit info");
    if success && !needs_login {
        let lines: Vec<&str> = output
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let summary = if lines.is_empty() {
            "authenticated".to_string()
        } else {
            lines.join(" | ")
        };
        (true, summary)
    } else if needs_login {
        (
            false,
            "not signed in (run: bazel run //tools/colab -- login)".to_string(),
        )
    } else {
        let first_err = output
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("colab usage failed");
        (false, first_err.to_string())
    }
}

fn print_readiness(report: &ReadinessReport) {
    match (&report.colab_bin, &report.colab_version) {
        (Some(bin), Some(ver)) => println!("colab CLI:   OK ({}, {ver})", bin.display()),
        (Some(bin), None) => println!("colab CLI:   OK ({})", bin.display()),
        (None, _) => {
            println!("colab CLI:   MISSING (run: bazel run //tools/devtool -- install colab)")
        }
    }
    if report.authenticated {
        println!("colab auth:  OK ({})", report.usage_summary);
    } else {
        println!("colab auth:  NEEDS LOGIN ({})", report.usage_summary);
    }
    match &report.ssh_pubkey {
        Some(key) => println!("ssh key:     OK ({})", key.display()),
        None => println!("ssh key:     MISSING (run: bazel run //tools/colab -- setup-ssh)"),
    }
    match &report.scribe_tool {
        Some(p) => println!("scribe tool: OK ({})", p.display()),
        None => println!("scribe tool: NOT INSTALLED ({})", "dev.vitruvian.scribe"),
    }
    match &report.speaker_tool {
        Some(p) => println!("speaker tool: OK ({})", p.display()),
        None => println!("speaker tool: NOT INSTALLED ({})", "dev.vitruvian.speaker"),
    }
}

fn cmd_status(env: &Env) -> i32 {
    let report = gather_readiness(env);
    print_readiness(&report);
    if report.is_ready() {
        0
    } else {
        1
    }
}

fn cmd_verify(env: &Env, live: bool, gpu: &str, audio: Option<&Path>) -> i32 {
    let report = gather_readiness(env);
    print_readiness(&report);

    let Some(ref scribe_bin) = report.scribe_tool else {
        eprintln!(
            "error: Vitruvian Scribe extension binary not found at {}",
            env.scribe_tool_path().display()
        );
        return 2;
    };
    let Some(ref speaker_bin) = report.speaker_tool else {
        eprintln!(
            "error: Vitruvian Speaker extension binary not found at {}",
            env.speaker_tool_path().display()
        );
        return 2;
    };

    if !live {
        return run_offline_verify(env, scribe_bin, speaker_bin);
    }

    if !report.is_ready() {
        eprintln!("error: live verification requires colab CLI, active Colab auth, and an ed25519/ecdsa SSH key");
        return 1;
    }

    run_live_verify(
        env,
        report.colab_bin.as_deref(),
        scribe_bin,
        speaker_bin,
        gpu,
        audio,
    )
}

fn run_offline_verify(env: &Env, scribe_bin: &Path, speaker_bin: &Path) -> i32 {
    println!("[1/2] Running Scribe --transcribe-colab dry run...");
    let scribe_out = Command::new(scribe_bin)
        .args([
            "--transcribe-colab",
            "/tmp/colab-verify-dryrun.m4a",
            "--diarize",
            "--no-history",
            "--json",
        ])
        .env("HOME", &env.home)
        .env("PATH", &env.path)
        .env("VITRUVIAN_SCRIBE_DRY_RUN", "1")
        .stdin(Stdio::null())
        .output();

    match scribe_out {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            if !stdout.contains("\"diarized\"") || !stdout.contains("colab:") {
                eprintln!("error: unexpected Scribe dry-run output: {stdout}");
                return 1;
            }
            println!("  PASS: Scribe dry-run returned diarized Colab JSON");
        }
        Ok(out) => {
            eprintln!(
                "error: Scribe dry-run failed ({}): {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            );
            return 1;
        }
        Err(err) => {
            eprintln!("error spawning Scribe {}: {err}", scribe_bin.display());
            return 2;
        }
    }

    println!("[2/2] Running Speaker --colab-tts status --json...");
    let speaker_out = Command::new(speaker_bin)
        .args(["--colab-tts", "status", "--json"])
        .env("HOME", &env.home)
        .env("PATH", &env.path)
        .stdin(Stdio::null())
        .output();

    match speaker_out {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !stdout.starts_with('{') {
                eprintln!("error: unexpected Speaker status JSON: {stdout}");
                return 1;
            }
            println!("  PASS: Speaker status returned {stdout}");
        }
        Ok(out) => {
            eprintln!(
                "error: Speaker status failed ({}): {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            );
            return 1;
        }
        Err(err) => {
            eprintln!("error spawning Speaker {}: {err}", speaker_bin.display());
            return 2;
        }
    }

    println!("Offline Colab smoke verification passed.");
    0
}

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Result<Self, String> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir)
            .map_err(|e| format!("failed to create temp dir {}: {e}", dir.display()))?;
        Ok(TempDirGuard { path: dir })
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct ColabTtsStopGuard<'a> {
    speaker_bin: &'a Path,
    env: &'a Env,
    armed: bool,
}

impl Drop for ColabTtsStopGuard<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        eprintln!("Cleaning up Colab TTS session via --colab-tts stop...");
        let _ = Command::new(self.speaker_bin)
            .args(["--colab-tts", "stop"])
            .env("HOME", &self.env.home)
            .env("PATH", &self.env.path)
            .stdin(Stdio::null())
            .status();
    }
}

fn run_live_verify(
    env: &Env,
    colab_bin: Option<&Path>,
    scribe_bin: &Path,
    speaker_bin: &Path,
    gpu: &str,
    audio_arg: Option<&Path>,
) -> i32 {
    let tmp = match TempDirGuard::new("vitruvian-colab-verify") {
        Ok(t) => t,
        Err(msg) => {
            eprintln!("error: {msg}");
            return 2;
        }
    };

    let audio_path = match audio_arg {
        Some(p) => {
            if !p.is_file() {
                eprintln!("error: audio file does not exist: {}", p.display());
                return 2;
            }
            p.to_path_buf()
        }
        None => {
            let sample = tmp.path.join("sample.aiff");
            let say_bin =
                find_on_path("say", &env.path).unwrap_or_else(|| PathBuf::from("/usr/bin/say"));
            println!(
                "[0/3] Generating sample speech clip with {}...",
                say_bin.display()
            );
            let say_out = Command::new(&say_bin)
                .arg("-o")
                .arg(&sample)
                .arg("Testing Vitruvian Scribe on Google Colab.")
                .stdin(Stdio::null())
                .output();
            match say_out {
                Ok(o) if o.status.success() && sample.is_file() => sample,
                Ok(o) => {
                    eprintln!(
                        "error: say failed ({}): {}",
                        o.status,
                        String::from_utf8_lossy(&o.stderr).trim()
                    );
                    return 2;
                }
                Err(err) => {
                    eprintln!("error: --audio not provided and say unavailable: {err}");
                    return 2;
                }
            }
        }
    };

    println!("[1/3] Running live Scribe --transcribe-colab on {gpu}...");
    let scribe_out = run_checked(
        scribe_bin,
        &[
            OsStr::new("--transcribe-colab"),
            audio_path.as_os_str(),
            OsStr::new("--gpu"),
            OsStr::new(gpu),
            OsStr::new("--model"),
            OsStr::new("large-v3-turbo"),
            OsStr::new("--no-history"),
            OsStr::new("--json"),
        ],
        env,
    );
    match scribe_out {
        Ok(stdout) => {
            if !stdout.contains("\"formattedText\"") && !stdout.contains("\"rawText\"") {
                eprintln!("error: Scribe live JSON missing transcript fields: {stdout}");
                return 1;
            }
            println!("  PASS: Scribe Colab transcription succeeded");
        }
        Err(msg) => {
            eprintln!("error: Scribe live verification failed: {msg}");
            return 1;
        }
    }

    println!("[2/3] Running live Speaker --voice-lab eval on {gpu}...");
    let voicelab_dir = tmp.path.join("voicelab");
    if let Err(msg) = run_checked(
        speaker_bin,
        &[
            OsStr::new("--voice-lab"),
            OsStr::new("eval"),
            OsStr::new("--text"),
            OsStr::new("The build is green."),
            OsStr::new("--models"),
            OsStr::new("qwen3-tts-bf16"),
            OsStr::new("--gpu"),
            OsStr::new(gpu),
            OsStr::new("--output"),
            voicelab_dir.as_os_str(),
        ],
        env,
    ) {
        eprintln!("error: Speaker Voice Lab live verification failed: {msg}");
        return 1;
    }
    if !voicelab_dir.join("report.json").is_file() || !voicelab_dir.join("index.html").is_file() {
        eprintln!(
            "error: Voice Lab output missing report.json or index.html in {}",
            voicelab_dir.display()
        );
        return 1;
    }
    println!("  PASS: Speaker Voice Lab generated report.json and index.html");

    println!("[3/3] Running live Speaker --colab-tts start/status/stop on {gpu}...");
    let mut guard = ColabTtsStopGuard {
        speaker_bin,
        env,
        armed: true,
    };
    if let Err(msg) = run_checked(
        speaker_bin,
        &[
            OsStr::new("--colab-tts"),
            OsStr::new("start"),
            OsStr::new("--gpu"),
            OsStr::new(gpu),
            OsStr::new("--model"),
            OsStr::new("qwen3-tts-bf16"),
            OsStr::new("--idle-minutes"),
            OsStr::new("15"),
        ],
        env,
    ) {
        eprintln!("error: Speaker --colab-tts start failed: {msg}");
        return 1;
    }

    match run_checked(
        speaker_bin,
        &[
            OsStr::new("--colab-tts"),
            OsStr::new("status"),
            OsStr::new("--json"),
        ],
        env,
    ) {
        Ok(stdout)
            if stdout.contains("\"active\":true") || stdout.contains("\"active\" : true") =>
        {
            println!("  PASS: Speaker Colab TTS tunnel is active");
        }
        Ok(stdout) => {
            eprintln!("error: expected active Colab TTS session, got: {stdout}");
            return 1;
        }
        Err(msg) => {
            eprintln!("error: Speaker --colab-tts status failed: {msg}");
            return 1;
        }
    }

    guard.armed = false;
    if let Err(msg) = run_checked(
        speaker_bin,
        &[OsStr::new("--colab-tts"), OsStr::new("stop")],
        env,
    ) {
        eprintln!("error: Speaker --colab-tts stop failed: {msg}");
        return 1;
    }

    if let Some(bin) = colab_bin {
        let _ = Command::new(bin)
            .arg("sessions")
            .env("HOME", &env.home)
            .env("PATH", &env.path)
            .stdin(Stdio::null())
            .status();
    }

    println!("Live Colab GPU end-to-end verification passed.");
    0
}

fn run_checked(bin: &Path, args: &[&OsStr], env: &Env) -> Result<String, String> {
    let out = Command::new(bin)
        .args(args)
        .env("HOME", &env.home)
        .env("PATH", &env.path)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("failed to run {}: {e}", bin.display()))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        return Err(format!(
            "exit {}: {} {}",
            out.status,
            stderr.trim(),
            stdout.trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests;
