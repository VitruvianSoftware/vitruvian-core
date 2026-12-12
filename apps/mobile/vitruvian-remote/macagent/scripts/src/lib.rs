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

//! Rust ports of `apps/mobile/vitruvian-remote/macagent/install.sh` and `pair.sh`.

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

pub const LABEL: &str = "com.vitruvian.remote-agent";
pub const BIN_REL_DIR: &str = ".local/bin";
pub const BIN_NAME: &str = "vitruvian-remote-agent";
pub const BIN_REL_PATH: &str = ".local/bin/vitruvian-remote-agent";
pub const LOG_REL_DIR: &str = "Library/Logs";
pub const LOG_REL_PATH: &str = "Library/Logs/vitruvian-remote-agent.log";
pub const PLIST_REL_DIR: &str = "Library/LaunchAgents";
pub const SIGN_ID: &str = "Vitruvian Remote Agent";
pub const BASE_URL: &str = "http://127.0.0.1:7411";
pub const HEALTHZ_URL: &str = "http://127.0.0.1:7411/healthz";
pub const RUNFILES_PKG_SUBDIR: &str = "_main/apps/mobile/vitruvian-remote/macagent";
pub const AGENT_APP_REL_DIR: &str =
    "Library/Application Support/com.vitruviansoftware.remote/Agent";
pub const AGENT_APP_NAME: &str = "Vitruvian Remote Agent.app";
pub const AGENT_APP_REL_PATH: &str =
    "Library/Application Support/com.vitruviansoftware.remote/Agent/Vitruvian Remote Agent.app";
pub const AGENT_APP_BIN_REL: &str = "Contents/MacOS/vitruvian-remote-agent";
pub const AGENT_BUNDLE_ID: &str = "com.vitruviansoftware.remote.agent";
pub const AGENT_ICON_FILE: &str = "AppIcon.icns";
/// The bundle's Info.plist, with `__VERSION__` where the agent's version goes.
pub const AGENT_INFO_PLIST: &str = include_str!("../../Resources/AgentInfo.plist");
/// The agent's source holding `VERSION`, the version it reports in /healthz
/// and release-please bumps; the bundle's version is read from it.
const AGENT_SERVER_RS: &str = include_str!("../../rs/src/server.rs");
/// Folders an install leaves beside the bundle only if it was interrupted.
const STAGING_PREFIX: &str = ".staging-";
const REPLACED_PREFIX: &str = ".replaced-";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallerPaths {
    pub bin_dir: PathBuf,
    pub bin: PathBuf,
    pub log_dir: PathBuf,
    pub log: PathBuf,
    pub plist_dir: PathBuf,
    pub plist: PathBuf,
    pub app_dir: PathBuf,
    pub app: PathBuf,
    pub app_bin: PathBuf,
}

impl InstallerPaths {
    pub fn for_home(home: &Path) -> Self {
        let bin_dir = home.join(BIN_REL_DIR);
        let bin = bin_dir.join(BIN_NAME);
        let log_dir = home.join(LOG_REL_DIR);
        let log = home.join(LOG_REL_PATH);
        let plist_dir = home.join(PLIST_REL_DIR);
        let plist = plist_dir.join(format!("{LABEL}.plist"));
        Self {
            bin_dir,
            bin,
            log_dir,
            log,
            plist_dir,
            plist,
            app_dir: home.join(AGENT_APP_REL_DIR),
            app: home.join(AGENT_APP_REL_PATH),
            app_bin: home.join(AGENT_APP_REL_PATH).join(AGENT_APP_BIN_REL),
        }
    }
}

/// What [`link_agent_command`] found at `~/.local/bin/vitruvian-remote-agent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkOutcome {
    /// Nothing: a first install.
    Created,
    /// A link already, now pointing at this install.
    Replaced,
    /// The binary an install from before the bundle copied there.
    ReplacedBinary,
}

/// Builds `Vitruvian Remote Agent.app` at `app` around the agent binary:
/// `Contents/Info.plist` ([`AGENT_INFO_PLIST`]), `Contents/MacOS/vitruvian-remote-agent`
/// and, when there is one, Remote's icon in `Contents/Resources`. Unsigned.
pub fn stage_agent_bundle(
    app: &Path,
    agent_bin: &Path,
    icon: Option<&Path>,
) -> std::io::Result<()> {
    let contents = app.join("Contents");
    let bin = app.join(AGENT_APP_BIN_REL);
    if let Some(parent) = bin.parent() {
        fs::create_dir_all(parent)?;
    }
    let info_plist = agent_info_plist().map_err(std::io::Error::other)?;
    fs::write(contents.join("Info.plist"), info_plist)?;
    fs::copy(agent_bin, &bin)?;
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755))?;
    if let Some(icon) = icon {
        let resources = contents.join("Resources");
        fs::create_dir_all(&resources)?;
        fs::copy(icon, resources.join(AGENT_ICON_FILE))?;
    }
    Ok(())
}

/// The string in `pub const VERSION: &str = "…";`.
pub fn parse_agent_version(server_rs: &str) -> Option<&str> {
    const MARKER: &str = "pub const VERSION: &str = \"";
    let line = server_rs
        .lines()
        .map(str::trim_start)
        .find(|l| l.starts_with(MARKER))?;
    let rest = &line[MARKER.len()..];
    let version = &rest[..rest.find('"')?];
    (!version.is_empty()).then_some(version)
}

/// The version of the agent this installer was built with.
pub fn agent_version() -> Option<&'static str> {
    parse_agent_version(AGENT_SERVER_RS)
}

/// [`AGENT_INFO_PLIST`] with the agent's version filled in.
pub fn agent_info_plist() -> Result<String, String> {
    let version = agent_version().ok_or("the agent's VERSION was not found in server.rs")?;
    Ok(AGENT_INFO_PLIST.replace("__VERSION__", &xml_escape(version)))
}

/// Removes the `.staging-*` and `.replaced-*` entries an interrupted install
/// left in `app_dir`; returns how many. Nothing else there is touched.
pub fn sweep_leftovers(app_dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(app_dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(STAGING_PREFIX) && !name.starts_with(REPLACED_PREFIX) {
            continue;
        }
        let path = entry.path();
        let gone = match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(&path).is_ok(),
            Ok(_) => fs::remove_file(&path).is_ok(),
            Err(_) => false,
        };
        if gone {
            removed += 1;
        }
    }
    removed
}

/// The summary's signing line.
pub fn signing_message(signed_with_identity: bool) -> String {
    if signed_with_identity {
        format!("signed as \"{SIGN_ID}\" (TCC grants survive reinstalls)")
    } else {
        format!(
            "ad-hoc signed: Accessibility, Full Disk Access, Automation and Screen Recording must be granted again after EVERY reinstall, or create the \"{SIGN_ID}\" identity (see README)"
        )
    }
}

/// The summary's "remove" line, every path quoted for the shell.
pub fn uninstall_line(service_target: &str, paths: &InstallerPaths) -> String {
    format!(
        "launchctl bootout {service_target}; rm {} {}; rm -r {}",
        shell_quote(&paths.plist.to_string_lossy()),
        shell_quote(&paths.bin.to_string_lossy()),
        shell_quote(&paths.app.to_string_lossy())
    )
}

/// Moves the signed bundle at `staged` to `dest`, replacing an older one.
/// The old bundle is moved aside first and deleted only once the new one is
/// in, so the path is never empty for long, and a failed move puts the old
/// bundle back. A running agent keeps its open binary until launchd
/// restarts it.
pub fn put_bundle_in_place(staged: &Path, dest: &Path) -> std::io::Result<()> {
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let aside = parent.join(format!("{REPLACED_PREFIX}{}", std::process::id()));
    let had_old = match fs::symlink_metadata(dest) {
        Ok(_) => {
            remove_any(&aside);
            fs::rename(dest, &aside)?;
            true
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    if let Err(e) = fs::rename(staged, dest) {
        if had_old {
            let _ = fs::rename(&aside, dest);
        }
        return Err(e);
    }
    if had_old {
        // Left behind only if this fails; the next install sweeps it.
        remove_any(&aside);
    }
    Ok(())
}

fn remove_any(path: &Path) {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => {
            let _ = fs::remove_dir_all(path);
        }
        Ok(_) => {
            let _ = fs::remove_file(path);
        }
        Err(_) => {}
    }
}

/// Makes `link` (`~/.local/bin/vitruvian-remote-agent`) a symlink to the
/// binary inside the bundle, so scripts and the Claude permission hook that
/// name the old path keep working. A binary copied there by an install from
/// before the bundle is replaced; anything else in the way (a folder) is
/// left alone and reported. The swap is a rename, so the path never goes
/// missing.
pub fn link_agent_command(link: &Path, target: &Path) -> Result<LinkOutcome, String> {
    let outcome = match fs::symlink_metadata(link) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => LinkOutcome::Created,
        Err(e) => return Err(format!("cannot inspect {}: {e}", link.display())),
        Ok(meta) if meta.file_type().is_symlink() => LinkOutcome::Replaced,
        Ok(meta) if meta.is_file() => LinkOutcome::ReplacedBinary,
        Ok(_) => {
            return Err(format!(
                "{} is in the way (not a file or a link); move it and install again",
                link.display()
            ))
        }
    };
    let file_name = link
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| BIN_NAME.to_string());
    let tmp = link.with_file_name(format!(".{file_name}.link-{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    std::os::unix::fs::symlink(target, &tmp)
        .map_err(|e| format!("cannot create a link at {}: {e}", tmp.display()))?;
    if let Err(e) = fs::rename(&tmp, link) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("cannot replace {}: {e}", link.display()));
    }
    Ok(outcome)
}

/// Remote's icon, which `bazel run :install` carries in its runfiles beside
/// this package (`../macmenu/Resources/AppIcon.icns`).
pub fn find_icon(src_dir: &Path) -> Option<PathBuf> {
    let icon = src_dir
        .parent()?
        .join("macmenu/Resources")
        .join(AGENT_ICON_FILE);
    icon.is_file().then_some(icon)
}

pub fn expand_tilde(arg: &str, home: &str) -> String {
    if arg == "~" {
        home.to_string()
    } else if let Some(rest) = arg.strip_prefix("~/") {
        format!("{home}/{rest}")
    } else {
        arg.to_string()
    }
}

pub fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn format_args_xml(args: &[String], home: &str) -> String {
    let mut xml = String::new();
    for arg in args {
        let expanded = expand_tilde(arg, home);
        let escaped = xml_escape(&expanded);
        xml.push_str("\t\t<string>");
        xml.push_str(&escaped);
        xml.push_str("</string>\n");
    }
    xml
}

pub fn render_plist(template: &str, bin: &Path, log: &Path, args_xml: &str) -> String {
    let bin_str = xml_escape(&bin.to_string_lossy());
    let log_str = xml_escape(&log.to_string_lossy());
    let mut out = String::with_capacity(template.len() + args_xml.len() + 128);
    for line in template.lines() {
        let replaced = line
            .replace("__BIN__", &bin_str)
            .replace("__LOG__", &log_str);
        if replaced == "__ARGS__" {
            out.push_str(args_xml);
        } else {
            out.push_str(&replaced);
            out.push('\n');
        }
    }
    out
}

/// Single-quotes `s` for a shell when it needs it (a path with spaces).
pub fn shell_quote(s: &str) -> String {
    let safe = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c));
    if safe {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}

pub fn is_executable(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111 != 0),
        Err(_) => false,
    }
}

pub fn resolve_src_dir(argv0: &str, runfiles_dir_env: Option<&str>) -> PathBuf {
    let runfiles = match runfiles_dir_env {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(format!("{argv0}.runfiles")),
    };
    let candidate = runfiles.join(RUNFILES_PKG_SUBDIR);
    if candidate.is_dir() {
        return candidate;
    }
    let exe_path = Path::new(argv0);
    if let Some(parent) = exe_path.parent() {
        if !parent.as_os_str().is_empty() {
            if let Ok(canon) = fs::canonicalize(parent) {
                return canon;
            }
            return parent.to_path_buf();
        }
    }
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn find_agent_binary(src_dir: &Path) -> Option<PathBuf> {
    let nested = src_dir.join("macagent_/macagent");
    if is_executable(&nested) {
        return Some(nested);
    }
    let flat = src_dir.join("macagent");
    if is_executable(&flat) {
        return Some(flat);
    }
    None
}

fn current_uname_s() -> String {
    Command::new("uname")
        .arg("-s")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn current_uid() -> Result<u32, String> {
    let output = Command::new("id")
        .arg("-u")
        .output()
        .map_err(|e| format!("failed to run id -u: {e}"))?;
    if !output.status.success() {
        return Err("id -u exited non-zero".to_string());
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u32>()
        .map_err(|e| format!("failed to parse uid: {e}"))
}

pub fn validate_pair_args(args: &[String]) -> Result<&[String], &'static str> {
    if args.len() < 2 {
        return Err(
            "usage: bazel run //mobile/android/remote/macagent:pair -- <six-digit code from the phone>",
        );
    }
    Ok(&args[1..])
}

pub fn run_pair(args: &[String]) -> i32 {
    let pair_args = match validate_pair_args(args) {
        Ok(rest) => rest,
        Err(msg) => {
            eprintln!("{msg}");
            return 2;
        }
    };

    let argv0 = args.first().map(|s| s.as_str()).unwrap_or("pair");
    let runfiles_env = env::var("RUNFILES_DIR").ok();
    let src_dir = resolve_src_dir(argv0, runfiles_env.as_deref());
    let bin = match find_agent_binary(&src_dir) {
        Some(b) => b,
        None => {
            eprintln!(
                "pair.sh: built agent not found under {} (run via: bazel run //apps/mobile/vitruvian-remote/macagent:pair -- <code>)",
                src_dir.display()
            );
            return 1;
        }
    };

    let status = Command::new(&bin).arg("pair").args(pair_args).status();
    match status {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("pair.sh: failed to execute {}: {e}", bin.display());
            1
        }
    }
}

pub fn run_install(args: &[String]) -> i32 {
    if current_uname_s() != "Darwin" {
        eprintln!("install.sh: this agent only runs on macOS");
        return 1;
    }

    let uid = match current_uid() {
        Ok(0) => {
            eprintln!("install.sh: do not run as root -- this is a per-user login item");
            return 1;
        }
        Ok(u) => u,
        Err(e) => {
            eprintln!("install.sh: {e}");
            return 1;
        }
    };

    let argv0 = args.first().map(|s| s.as_str()).unwrap_or("install");
    let runfiles_env = env::var("RUNFILES_DIR").ok();
    let src_dir = resolve_src_dir(argv0, runfiles_env.as_deref());
    let plist_src = src_dir.join(format!("{LABEL}.plist"));
    let bin_src = match find_agent_binary(&src_dir) {
        Some(b) if plist_src.is_file() => b,
        _ => {
            eprintln!(
                "install.sh: built agent or plist not found under {} (run via: bazel run //apps/mobile/vitruvian-remote/macagent:install)",
                src_dir.display()
            );
            return 1;
        }
    };

    let home = match env::var("HOME") {
        Ok(h) if !h.is_empty() => h,
        _ => {
            eprintln!("install.sh: HOME is not set");
            return 1;
        }
    };
    let paths = InstallerPaths::for_home(Path::new(&home));
    let extra_args = if args.len() > 1 { &args[1..] } else { &[] };
    let args_xml = format_args_xml(extra_args, &home);

    for dir in [
        &paths.bin_dir,
        &paths.log_dir,
        &paths.plist_dir,
        &paths.app_dir,
    ] {
        if let Err(e) = fs::create_dir_all(dir) {
            eprintln!("install.sh: failed to create {}: {e}", dir.display());
            return 1;
        }
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o755));
    }

    // Build and sign the bundle beside its final place, then swap it in, so a
    // failed build never leaves half a bundle where launchd looks.
    sweep_leftovers(&paths.app_dir);
    let staging = paths
        .app_dir
        .join(format!("{STAGING_PREFIX}{}", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    let staged_app = staging.join(AGENT_APP_NAME);
    let icon = find_icon(&src_dir);
    if let Err(e) = stage_agent_bundle(&staged_app, &bin_src, icon.as_deref()) {
        eprintln!("install.sh: failed to build {}: {e}", staged_app.display());
        let _ = fs::remove_dir_all(&staging);
        return 1;
    }

    let has_sign_id = Command::new("security")
        .args(["find-identity", "-p", "codesigning"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains(&format!("\"{SIGN_ID}\"")))
        .unwrap_or(false);

    // The bundle's identifier comes from its Info.plist. Without the identity
    // it is still signed (ad hoc), so the Info.plist is sealed into it.
    let identity = if has_sign_id { SIGN_ID } else { "-" };
    let signed = Command::new("codesign")
        .args(["--force", "--sign", identity])
        .arg(&staged_app)
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !signed {
        eprintln!(
            "install.sh: codesign of {} with \"{identity}\" failed",
            staged_app.display()
        );
        let _ = fs::remove_dir_all(&staging);
        return 1;
    }
    let signed_msg = signing_message(has_sign_id);

    let replaced_old = paths.app.exists();
    if let Err(e) = put_bundle_in_place(&staged_app, &paths.app) {
        eprintln!(
            "install.sh: failed to move the bundle to {}: {e}",
            paths.app.display()
        );
        let _ = fs::remove_dir_all(&staging);
        return 1;
    }
    let _ = fs::remove_dir_all(&staging);

    let link_outcome = match link_agent_command(&paths.bin, &paths.app_bin) {
        Ok(outcome) => outcome,
        Err(e) => {
            eprintln!("install.sh: {e}");
            return 1;
        }
    };

    let template = match fs::read_to_string(&plist_src) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("install.sh: failed to read {}: {e}", plist_src.display());
            return 1;
        }
    };
    // launchd starts the binary inside the bundle, so macOS knows the agent
    // as "Vitruvian Remote Agent" and asks with the bundle's reasons.
    let rendered_plist = render_plist(&template, &paths.app_bin, &paths.log, &args_xml);
    if let Err(e) = fs::write(&paths.plist, &rendered_plist) {
        eprintln!("install.sh: failed to write {}: {e}", paths.plist.display());
        return 1;
    }
    let _ = fs::set_permissions(&paths.plist, fs::Permissions::from_mode(0o644));

    let lint_ok = Command::new("plutil")
        .arg("-lint")
        .arg(&paths.plist)
        .stdout(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !lint_ok {
        eprintln!(
            "install.sh: plutil -lint failed for {}",
            paths.plist.display()
        );
        return 1;
    }

    let service_target = format!("gui/{uid}/{LABEL}");
    let domain_target = format!("gui/{uid}");
    let _ = Command::new("launchctl")
        .args(["bootout", &service_target])
        .stderr(std::process::Stdio::null())
        .status();

    for _ in 0..50 {
        let still_loaded = Command::new("launchctl")
            .args(["print", &service_target])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !still_loaded {
            break;
        }
        thread::sleep(Duration::from_millis(200));
    }

    if !Command::new("launchctl")
        .args(["bootstrap", &domain_target])
        .arg(&paths.plist)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
    {
        eprintln!("install.sh: launchctl bootstrap failed");
        return 1;
    }

    if !Command::new("launchctl")
        .args(["enable", &service_target])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
    {
        eprintln!("install.sh: launchctl enable failed");
        return 1;
    }

    let _ = Command::new("launchctl")
        .args(["kickstart", "-k", &service_target])
        .stderr(std::process::Stdio::null())
        .status();

    for _ in 0..10 {
        let healthy = Command::new("curl")
            .args(["-fsS", "--max-time", "1", HEALTHZ_URL])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if healthy {
            let extracted_args = Command::new("plutil")
                .args(["-extract", "ProgramArguments", "json", "-o", "-"])
                .arg(&paths.plist)
                .stderr(std::process::Stdio::null())
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).replace('\n', ""))
                .unwrap_or_default();
            println!("vitruvian-remote-agent installed and answering on {BASE_URL}");
            println!("  signing: {signed_msg}");
            println!("  app:    {}", paths.app.display());
            println!(
                "  binary: {} -> {}",
                paths.bin.display(),
                paths.app_bin.display()
            );
            if link_outcome == LinkOutcome::ReplacedBinary && !replaced_old {
                println!(
                    "  note:   the agent is an app now, so macOS sees a new app: grant Screen Recording,"
                );
                println!(
                    "          Accessibility and Full Disk Access again, to \"Vitruvian Remote Agent\""
                );
            }
            if icon.is_none() {
                println!("  icon:   Remote's icon was not found; the app shows the generic one");
            }
            println!("  args:   {extracted_args}");
            println!("  plist:  {}", paths.plist.display());
            println!("  log:    {}", paths.log.display());
            println!("  try:    curl -s {BASE_URL}/v1/metrics | jq .");
            println!(
                "  mcp:    {home}/.config/vitruvian-remote-agent/mcp-token (0600) -- the phone bridge's token"
            );
            println!("          claude mcp add --transport http phone {BASE_URL}/mcp/phone \\");
            println!(
                "            --header \"Authorization: Bearer $(cat ~/.config/vitruvian-remote-agent/mcp-token)\""
            );
            println!("  remove: {}", uninstall_line(&service_target, &paths));
            return 0;
        }
        thread::sleep(Duration::from_millis(500));
    }

    eprintln!(
        "install.sh: agent did not answer on :7411 within 5s -- see {}",
        paths.log.display()
    );
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!(
            "macagent-scripts-test-{label}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn installer_paths_match_contract() {
        let home = Path::new("/Users/tester");
        let p = InstallerPaths::for_home(home);
        assert_eq!(p.bin_dir, PathBuf::from("/Users/tester/.local/bin"));
        assert_eq!(
            p.bin,
            PathBuf::from("/Users/tester/.local/bin/vitruvian-remote-agent")
        );
        assert_eq!(p.log_dir, PathBuf::from("/Users/tester/Library/Logs"));
        assert_eq!(
            p.log,
            PathBuf::from("/Users/tester/Library/Logs/vitruvian-remote-agent.log")
        );
        assert_eq!(
            p.plist_dir,
            PathBuf::from("/Users/tester/Library/LaunchAgents")
        );
        assert_eq!(
            p.plist,
            PathBuf::from("/Users/tester/Library/LaunchAgents/com.vitruvian.remote-agent.plist")
        );
        assert_eq!(BASE_URL, "http://127.0.0.1:7411");
        assert_eq!(
            p.app_dir,
            PathBuf::from(
                "/Users/tester/Library/Application Support/com.vitruviansoftware.remote/Agent"
            )
        );
        assert_eq!(
            p.app,
            PathBuf::from("/Users/tester/Library/Application Support/com.vitruviansoftware.remote/Agent/Vitruvian Remote Agent.app")
        );
        assert_eq!(
            p.app_bin,
            PathBuf::from("/Users/tester/Library/Application Support/com.vitruviansoftware.remote/Agent/Vitruvian Remote Agent.app/Contents/MacOS/vitruvian-remote-agent")
        );
        assert_eq!(p.app, home.join(AGENT_APP_REL_PATH));
    }

    /// The value after `<key>key</key>`: a string's text, or "true"/"false".
    fn plist_value(plist: &str, key: &str) -> Option<String> {
        let marker = format!("<key>{key}</key>");
        let rest = plist[plist.find(&marker)? + marker.len()..].trim_start();
        if let Some(text) = rest.strip_prefix("<string>") {
            return Some(text[..text.find("</string>")?].to_string());
        }
        if rest.starts_with("<true/>") {
            return Some("true".to_string());
        }
        if rest.starts_with("<false/>") {
            return Some("false".to_string());
        }
        None
    }

    #[test]
    fn agent_version_comes_from_the_agents_own_constant() {
        let version = agent_version().expect("server.rs names VERSION");
        assert!(
            !version.is_empty() && version.split('.').all(|p| p.parse::<u32>().is_ok()),
            "{version}"
        );
        assert_eq!(
            parse_agent_version(
                "x\npub const VERSION: &str = \"1.2.3\"; // x-release-please-version\n"
            ),
            Some("1.2.3")
        );
        assert_eq!(parse_agent_version("no version here"), None);
    }

    #[test]
    fn agent_info_plist_describes_the_bundle() {
        assert!(AGENT_INFO_PLIST.contains("__VERSION__"));
        let rendered = agent_info_plist().unwrap();
        let plist = rendered.as_str();
        assert!(!plist.contains("__VERSION__"));
        let version = agent_version().unwrap();
        assert_eq!(
            plist_value(plist, "CFBundleShortVersionString").as_deref(),
            Some(version)
        );
        assert_eq!(
            plist_value(plist, "CFBundleVersion").as_deref(),
            Some(version)
        );
        assert_eq!(
            plist_value(plist, "CFBundleIdentifier").as_deref(),
            Some(AGENT_BUNDLE_ID)
        );
        assert_eq!(
            plist_value(plist, "CFBundleExecutable").as_deref(),
            Some(BIN_NAME)
        );
        assert!(AGENT_APP_BIN_REL.ends_with(&format!("/{BIN_NAME}")));
        assert_eq!(
            plist_value(plist, "CFBundlePackageType").as_deref(),
            Some("APPL")
        );
        assert_eq!(plist_value(plist, "LSUIElement").as_deref(), Some("true"));
        assert_eq!(
            plist_value(plist, "CFBundleIconFile").as_deref(),
            Some("AppIcon")
        );
        assert_eq!(
            plist_value(plist, "CFBundleName").as_deref(),
            Some("Vitruvian Remote Agent")
        );
        // What the agent itself uses: said plainly.
        for key in [
            "NSAppleEventsUsageDescription",
            "NSLocalNetworkUsageDescription",
            "NSDownloadsFolderUsageDescription",
        ] {
            let text = plist_value(plist, key).unwrap_or_else(|| panic!("{key} missing"));
            assert!(text.starts_with("Vitruvian Remote "), "{key}: {text}");
        }
        // What only a command run through /v1/exec uses: who wants it, and
        // that the agent itself does not.
        for key in [
            "NSDesktopFolderUsageDescription",
            "NSDocumentsFolderUsageDescription",
            "NSCameraUsageDescription",
            "NSMicrophoneUsageDescription",
            "NSContactsUsageDescription",
            "NSCalendarsUsageDescription",
            "NSCalendarsFullAccessUsageDescription",
            "NSCalendarsWriteOnlyAccessUsageDescription",
            "NSRemindersUsageDescription",
            "NSRemindersFullAccessUsageDescription",
            "NSPhotoLibraryUsageDescription",
            "NSLocationUsageDescription",
            "NSLocationWhenInUseUsageDescription",
            "NSBluetoothAlwaysUsageDescription",
            "NSAudioCaptureUsageDescription",
            "NSNetworkVolumesUsageDescription",
            "NSRemovableVolumesUsageDescription",
        ] {
            let text = plist_value(plist, key).unwrap_or_else(|| panic!("{key} missing"));
            assert!(
                text.starts_with(
                    "A command your paired phone runs through Vitruvian Remote wants to "
                ),
                "{key}: {text}"
            );
            assert!(text.contains("Vitruvian Remote does not "), "{key}: {text}");
            assert!(text.ends_with(" itself."), "{key}: {text}");
        }
    }

    #[test]
    fn launchd_plist_runs_the_binary_inside_the_bundle() {
        let template = include_str!("../../com.vitruvian.remote-agent.plist");
        let p = InstallerPaths::for_home(Path::new("/Users/R&D"));
        let rendered = render_plist(template, &p.app_bin, &p.log, "");
        let program = "<array>\n\t\t<string>/Users/R&amp;D/Library/Application Support/com.vitruviansoftware.remote/Agent/Vitruvian Remote Agent.app/Contents/MacOS/vitruvian-remote-agent</string>\n";
        assert!(rendered.contains(program), "{rendered}");
        assert!(rendered
            .contains("<string>/Users/R&amp;D/Library/Logs/vitruvian-remote-agent.log</string>"));
        assert!(!rendered.contains("__BIN__"));
    }

    #[test]
    fn stage_agent_bundle_lays_out_the_app() {
        let dir = make_temp_dir("stage-bundle");
        let agent = dir.join("macagent");
        fs::write(&agent, b"agent-binary").unwrap();
        let icon = dir.join("AppIcon.icns");
        fs::write(&icon, b"icon").unwrap();
        let app = dir.join("out").join(AGENT_APP_NAME);

        stage_agent_bundle(&app, &agent, Some(&icon)).unwrap();
        let bin = app.join(AGENT_APP_BIN_REL);
        assert_eq!(fs::read(&bin).unwrap(), b"agent-binary");
        assert!(is_executable(&bin));
        assert_eq!(
            fs::read_to_string(app.join("Contents/Info.plist")).unwrap(),
            agent_info_plist().unwrap()
        );
        assert_eq!(
            fs::read(app.join("Contents/Resources").join(AGENT_ICON_FILE)).unwrap(),
            b"icon"
        );

        // No icon at hand: the bundle still works, with the generic icon.
        let bare = dir.join("bare").join(AGENT_APP_NAME);
        stage_agent_bundle(&bare, &agent, None).unwrap();
        assert!(is_executable(&bare.join(AGENT_APP_BIN_REL)));
        assert!(!bare
            .join("Contents/Resources")
            .join(AGENT_ICON_FILE)
            .exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn put_bundle_in_place_replaces_the_old_bundle() {
        let dir = make_temp_dir("bundle-in-place");
        let dest = dir.join("Agent").join(AGENT_APP_NAME);
        fs::create_dir_all(dest.join("Contents")).unwrap();
        fs::write(dest.join("Contents/stale"), b"old").unwrap();
        let staged = dir.join("staging").join(AGENT_APP_NAME);
        fs::create_dir_all(staged.join("Contents")).unwrap();
        fs::write(staged.join("Contents/Info.plist"), b"new").unwrap();

        put_bundle_in_place(&staged, &dest).unwrap();
        assert!(!dest.join("Contents/stale").exists());
        assert_eq!(fs::read(dest.join("Contents/Info.plist")).unwrap(), b"new");
        assert!(!staged.exists());

        // First install: no old bundle, no Agent folder yet.
        let fresh_dest = dir.join("fresh/Agent").join(AGENT_APP_NAME);
        let staged2 = dir.join("staging2").join(AGENT_APP_NAME);
        fs::create_dir_all(staged2.join("Contents")).unwrap();
        put_bundle_in_place(&staged2, &fresh_dest).unwrap();
        assert!(fresh_dest.join("Contents").is_dir());

        // The old bundle was moved aside, not deleted first, and is gone now.
        let leftovers: Vec<_> = fs::read_dir(dir.join("Agent"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(leftovers, vec![AGENT_APP_NAME.to_string()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn put_bundle_in_place_keeps_the_old_bundle_when_the_new_one_cannot_move_in() {
        let dir = make_temp_dir("bundle-restore");
        let dest = dir.join("Agent").join(AGENT_APP_NAME);
        fs::create_dir_all(dest.join("Contents")).unwrap();
        fs::write(dest.join("Contents/Info.plist"), b"old").unwrap();
        let missing = dir.join("staging").join(AGENT_APP_NAME);

        assert!(put_bundle_in_place(&missing, &dest).is_err());
        assert_eq!(fs::read(dest.join("Contents/Info.plist")).unwrap(), b"old");
        let names: Vec<_> = fs::read_dir(dir.join("Agent"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec![AGENT_APP_NAME.to_string()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sweep_leftovers_clears_what_an_interrupted_install_left() {
        let dir = make_temp_dir("sweep");
        let app_dir = dir.join("Agent");
        fs::create_dir_all(app_dir.join(".staging-123").join(AGENT_APP_NAME)).unwrap();
        fs::create_dir_all(app_dir.join(".replaced-456")).unwrap();
        fs::write(app_dir.join(".staging-789"), b"a stray file").unwrap();
        fs::create_dir_all(app_dir.join(AGENT_APP_NAME).join("Contents")).unwrap();
        fs::write(app_dir.join("notes.txt"), b"someone else's").unwrap();

        assert_eq!(sweep_leftovers(&app_dir), 3);
        let mut names: Vec<_> = fs::read_dir(&app_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec![AGENT_APP_NAME.to_string(), "notes.txt".to_string()]
        );

        // No Agent folder yet (a first install): nothing to do.
        assert_eq!(sweep_leftovers(&dir.join("missing")), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ad_hoc_message_names_every_permission_to_grant_again() {
        let msg = signing_message(false);
        for name in [
            "Accessibility",
            "Full Disk Access",
            "Automation",
            "Screen Recording",
        ] {
            assert!(msg.contains(name), "{msg}");
        }
        assert!(msg.contains("EVERY reinstall"), "{msg}");
        assert!(signing_message(true).contains("survive reinstalls"));
    }

    #[test]
    fn uninstall_line_quotes_every_path() {
        let p = InstallerPaths::for_home(Path::new("/Users/Jo Smith"));
        let line = uninstall_line("gui/501/com.vitruvian.remote-agent", &p);
        assert_eq!(
            line,
            "launchctl bootout gui/501/com.vitruvian.remote-agent; \
             rm '/Users/Jo Smith/Library/LaunchAgents/com.vitruvian.remote-agent.plist' \
             '/Users/Jo Smith/.local/bin/vitruvian-remote-agent'; \
             rm -r '/Users/Jo Smith/Library/Application Support/com.vitruviansoftware.remote/Agent/Vitruvian Remote Agent.app'"
        );
    }

    #[test]
    fn link_agent_command_points_local_bin_into_the_bundle() {
        let dir = make_temp_dir("link-command");
        let target = dir.join(AGENT_APP_NAME).join(AGENT_APP_BIN_REL);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"agent").unwrap();
        let link = dir.join(".local/bin").join(BIN_NAME);
        fs::create_dir_all(link.parent().unwrap()).unwrap();

        // First install.
        assert_eq!(link_agent_command(&link, &target), Ok(LinkOutcome::Created));
        assert_eq!(fs::read_link(&link).unwrap(), target);

        // Reinstall: the link is replaced, still pointing into the bundle.
        assert_eq!(
            link_agent_command(&link, &target),
            Ok(LinkOutcome::Replaced)
        );
        assert_eq!(fs::read_link(&link).unwrap(), target);

        // Upgrade from a bare-binary install: the copied binary becomes the link.
        fs::remove_file(&link).unwrap();
        fs::write(&link, b"old bare binary").unwrap();
        assert_eq!(
            link_agent_command(&link, &target),
            Ok(LinkOutcome::ReplacedBinary)
        );
        assert_eq!(fs::read_link(&link).unwrap(), target);
        assert_eq!(fs::read(&link).unwrap(), b"agent");

        // Something else in the way is left alone.
        let blocked = dir.join("blocked").join(BIN_NAME);
        fs::create_dir_all(&blocked).unwrap();
        assert!(link_agent_command(&blocked, &target).is_err());
        assert!(blocked.is_dir());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_icon_uses_the_menu_apps_icon_from_runfiles() {
        let dir = make_temp_dir("find-icon");
        let src_dir = dir.join("macagent");
        fs::create_dir_all(&src_dir).unwrap();
        assert_eq!(find_icon(&src_dir), None);
        let icon = dir.join("macmenu/Resources").join(AGENT_ICON_FILE);
        fs::create_dir_all(icon.parent().unwrap()).unwrap();
        fs::write(&icon, b"icon").unwrap();
        assert_eq!(find_icon(&src_dir), Some(icon));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tilde_expansion_handles_bare_and_prefixed_paths() {
        assert_eq!(expand_tilde("~", "/Users/alice"), "/Users/alice");
        assert_eq!(
            expand_tilde("~/.kube/config", "/Users/alice"),
            "/Users/alice/.kube/config"
        );
        assert_eq!(expand_tilde("--kubeconfig", "/Users/alice"), "--kubeconfig");
        assert_eq!(expand_tilde("~other/file", "/Users/alice"), "~other/file");
    }

    #[test]
    fn xml_escape_escapes_four_special_chars() {
        assert_eq!(xml_escape("a&b<c>d\"e'f"), "a&amp;b&lt;c&gt;d&quot;e'f");
    }

    #[test]
    fn format_args_xml_expands_tilde_and_escapes() {
        let args = vec![
            "--kubeconfig".to_string(),
            "~/.kube/cluster.yaml".to_string(),
            "--filter".to_string(),
            "a&b<\"c\">".to_string(),
        ];
        let xml = format_args_xml(&args, "/Users/james");
        assert_eq!(
            xml,
            "\t\t<string>--kubeconfig</string>\n\t\t<string>/Users/james/.kube/cluster.yaml</string>\n\t\t<string>--filter</string>\n\t\t<string>a&amp;b&lt;&quot;c&quot;&gt;</string>\n"
        );
    }

    #[test]
    fn render_plist_substitutes_placeholders() {
        let template = "\
<dict>
\t<key>ProgramArguments</key>
\t<array>
\t\t<string>__BIN__</string>
__ARGS__
\t</array>
\t<key>StandardOutPath</key>
\t<string>__LOG__</string>
</dict>
";
        let args_xml = format_args_xml(&["--port".into(), "7411".into()], "/Users/test");
        let rendered = render_plist(
            template,
            Path::new("/Users/test/.local/bin/vitruvian-remote-agent"),
            Path::new("/Users/test/Library/Logs/vitruvian-remote-agent.log"),
            &args_xml,
        );
        assert!(rendered.contains("<string>/Users/test/.local/bin/vitruvian-remote-agent</string>"));
        assert!(rendered.contains("\t\t<string>--port</string>\n\t\t<string>7411</string>\n"));
        assert!(rendered
            .contains("<string>/Users/test/Library/Logs/vitruvian-remote-agent.log</string>"));
        assert!(!rendered.contains("__BIN__"));
        assert!(!rendered.contains("__LOG__"));
        assert!(!rendered.contains("__ARGS__"));
    }

    #[test]
    fn find_agent_binary_prefers_nested_then_flat() {
        let dir = make_temp_dir("find-bin");
        assert!(find_agent_binary(&dir).is_none());

        let flat = dir.join("macagent");
        fs::write(&flat, b"#!/bin/sh\n").unwrap();
        fs::set_permissions(&flat, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(find_agent_binary(&dir), Some(flat.clone()));

        let nested_dir = dir.join("macagent_");
        fs::create_dir_all(&nested_dir).unwrap();
        let nested = nested_dir.join("macagent");
        fs::write(&nested, b"#!/bin/sh\n").unwrap();
        fs::set_permissions(&nested, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(find_agent_binary(&dir), Some(nested));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_src_dir_uses_runfiles_when_present() {
        let dir = make_temp_dir("runfiles");
        let pkg_dir = dir.join(RUNFILES_PKG_SUBDIR);
        fs::create_dir_all(&pkg_dir).unwrap();

        let resolved = resolve_src_dir("/fake/install", Some(&dir.to_string_lossy()));
        assert_eq!(resolved, pkg_dir);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn validate_pair_args_requires_code() {
        let empty = vec!["pair".to_string()];
        assert!(validate_pair_args(&empty).is_err());

        let with_code = vec!["pair".to_string(), "482917".to_string()];
        assert_eq!(
            validate_pair_args(&with_code).unwrap(),
            &["482917".to_string()]
        );
    }

    #[test]
    fn run_pair_without_args_exits_two() {
        let code = run_pair(&["pair".to_string()]);
        assert_eq!(code, 2);
    }
}
