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

//! Finder's right-click "Send File via Vitruvian Remote".
//!
//! Two subcommands:
//!
//! * `send-file` posts each file to the running agent's
//!   `POST /v1/phone/share` over loopback, with the paired bearer token.
//! * `install-finder-service` writes (or removes) a macOS Services workflow bundle
//!   in `~/Library/Services` whose shell script finds the agent and runs
//!   `send-file --notify` on the selected files.
//!
//! Nothing here builds AppleScript or shell from a filename: notifications
//! pass text as `osascript` arguments, and the one value baked into the
//! script (`--agent-bin`) is shell-quoted and then XML-escaped.

use std::fs;
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use vitruvian_remote_macagent_metrics::json::{JsonMap, JsonValue};

use crate::hook::shell_quote;
use crate::http_util::http_request;
use crate::pair::{default_config_dir, expand_home};
use crate::server::DEFAULT_PORT;

/// The Services menu item, and the bundle's name without `.workflow`.
pub const SERVICE_NAME: &str = "Send File via Vitruvian Remote";
/// Bundle identifier for the generated macOS Services workflow.
pub const SERVICE_BUNDLE_ID: &str = "com.vitruviansoftware.remote.services.sendFile";
/// The marker `install-finder-service --remove --record-opt-out` leaves so
/// an installer that runs on every launch knows not to put it back.
pub const OPT_OUT_MARKER: &str = "finder-service-disabled";
/// Overrides the agent port when `--port` is not given.
pub const PORT_ENV: &str = "VITRUVIAN_REMOTE_AGENT_PORT";

const NOTIFY_TITLE: &str = "Vitruvian Remote";
/// Staging hashes the whole file before the agent answers, so a large video
/// takes a while.
const SHARE_TIMEOUT: Duration = Duration::from_secs(120);

/// Where the script looks for the agent after `--agent-bin`, in order.
pub const AGENT_CANDIDATES: [&str; 4] = [
    "$HOME/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.remote/bin/vitruvian-remote-agent",
    "/Applications/VitruvianRemote.app/Contents/MacOS/vitruvian-remote-agent",
    "$HOME/Applications/VitruvianRemote.app/Contents/MacOS/vitruvian-remote-agent",
    "$HOME/.local/bin/vitruvian-remote-agent",
];

// ---------------------------------------------------------------------------
// Flag parsing
// ---------------------------------------------------------------------------

/// Matches `--name VALUE` or `--name=VALUE`. Returns `Ok(None)` when `arg`
/// is a different flag, and advances `i` past a separate value.
fn flag_value(args: &[String], i: &mut usize, name: &str) -> Result<Option<String>, String> {
    let arg = &args[*i];
    if arg == name {
        *i += 1;
        return match args.get(*i) {
            Some(v) => Ok(Some(v.clone())),
            None => Err(format!("missing value for {}", name)),
        };
    }
    if let Some(v) = arg.strip_prefix(name).and_then(|r| r.strip_prefix('=')) {
        return Ok(Some(v.to_string()));
    }
    Ok(None)
}

/// A valid, non-zero port.
pub fn parse_port(s: &str) -> Option<u16> {
    match s.trim().parse::<u16>() {
        Ok(0) | Err(_) => None,
        Ok(p) => Some(p),
    }
}

/// `--port`, else a valid `VITRUVIAN_REMOTE_AGENT_PORT`, else 7411.
pub fn resolve_port(flag: Option<u16>, env: Option<&str>) -> u16 {
    flag.or_else(|| env.and_then(parse_port))
        .or_else(|| parse_port(DEFAULT_PORT))
        .unwrap_or(7411)
}

// ---------------------------------------------------------------------------
// send-file
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct SendOpts {
    pub config_dir: PathBuf,
    pub port: Option<u16>,
    pub notify: bool,
    pub paths: Vec<String>,
}

pub fn parse_send_args(args: &[String]) -> Result<SendOpts, String> {
    let mut opts = SendOpts {
        config_dir: default_config_dir(),
        port: None,
        notify: false,
        paths: Vec::new(),
    };
    let mut i = 0;
    let mut flags_done = false;
    while i < args.len() {
        let a = &args[i];
        if flags_done || !a.starts_with('-') || a == "-" {
            opts.paths.push(a.clone());
        } else if a == "--" {
            flags_done = true;
        } else if a == "--notify" {
            opts.notify = true;
        } else if let Some(v) = flag_value(args, &mut i, "--config-dir")? {
            opts.config_dir = expand_home(&v);
        } else if let Some(v) = flag_value(args, &mut i, "--port")? {
            opts.port = Some(
                parse_port(&v)
                    .ok_or_else(|| format!("--port {:?} is not a valid port (want 1-65535)", v))?,
            );
        } else {
            return Err(format!(
                "unknown flag {:?} for send-file (want --config-dir, --port, --notify; \
                 put -- before a filename that starts with -)",
                a
            ));
        }
        i += 1;
    }
    if opts.paths.is_empty() {
        return Err(
            "usage: vitruvian-remote-agent send-file [--config-dir DIR] [--port PORT] [--notify] <path>..."
                .to_string(),
        );
    }
    Ok(opts)
}

/// Canonical path of a regular file, or an error that names it.
pub fn validate_file(raw: &str) -> Result<PathBuf, String> {
    let canon = fs::canonicalize(raw).map_err(|e| format!("cannot send {:?}: {}", raw, e))?;
    if !fs::metadata(&canon).is_ok_and(|m| m.is_file()) {
        let what = if canon.is_dir() {
            "it is a folder; only files can be sent"
        } else {
            "it is not a regular file"
        };
        return Err(format!("cannot send {:?}: {}", raw, what));
    }
    Ok(canon)
}

/// The paired bearer token from `<config_dir>/token`.
pub fn read_token(config_dir: &Path) -> Result<String, String> {
    let path = config_dir.join("token");
    let tok = fs::read_to_string(&path).map_err(|e| {
        format!(
            "no agent token at {} ({}): install the agent and pair a phone first",
            path.display(),
            e
        )
    })?;
    let tok = tok.trim().to_string();
    if tok.is_empty() {
        return Err(format!(
            "the agent token at {} is empty: run `vitruvian-remote-agent token` to issue one",
            path.display()
        ));
    }
    Ok(tok)
}

/// `{"kind":"file","path":"..."}`, escaped by the JSON writer.
pub fn share_body(path: &Path) -> String {
    let mut m = JsonMap::new();
    m.push("kind", JsonValue::Str("file"));
    m.push("path", JsonValue::Str(path.to_string_lossy().into_owned()));
    m.into_value().to_json_string()
}

/// The reason in a failed response: its JSON `error` or `message`, else the
/// trimmed body, else just the status.
pub fn describe_http_error(status: u16, body: &[u8]) -> String {
    if let Ok(v) = JsonValue::parse_bytes(body) {
        for key in ["error", "message"] {
            if let Some(s) = v.get(key).and_then(|x| x.as_str()) {
                if !s.trim().is_empty() {
                    return format!("HTTP {}: {}", status, s.trim());
                }
            }
        }
    }
    let text = String::from_utf8_lossy(body);
    let text = text.trim();
    if text.is_empty() {
        format!("HTTP {}", status)
    } else {
        format!("HTTP {}: {}", status, text)
    }
}

fn display_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string_lossy().into_owned())
}

/// Validates every file and the token first, then shares each in turn.
/// Returns the success line ("Sent photo.jpg to phone").
pub fn send_files(opts: &SendOpts, port: u16) -> Result<String, String> {
    if opts.paths.is_empty() {
        return Err("no files to send".to_string());
    }
    let files = opts
        .paths
        .iter()
        .map(|p| validate_file(p))
        .collect::<Result<Vec<_>, _>>()?;
    let token = read_token(&opts.config_dir)?;
    let auth = format!("Bearer {}", token);
    let url = format!("http://127.0.0.1:{}/v1/phone/share", port);
    for f in &files {
        let body = share_body(f);
        let (status, _, resp) = http_request(
            "POST",
            &url,
            &[
                ("Authorization", auth.as_str()),
                ("Content-Type", "application/json"),
            ],
            Some(body.as_bytes()),
            SHARE_TIMEOUT,
        )
        .map_err(|e| {
            format!(
                "could not reach the agent on 127.0.0.1:{} ({}): is it running?",
                port, e
            )
        })?;
        if !(200..300).contains(&status) {
            return Err(format!(
                "sending {} failed: {}",
                display_name(f),
                describe_http_error(status, &resp)
            ));
        }
    }
    Ok(if files.len() == 1 {
        format!("Sent {} to phone", display_name(&files[0]))
    } else {
        format!("Sent {} files to phone", files.len())
    })
}

/// Posts a macOS notification. The text goes in as `osascript` arguments,
/// never into the script, so a filename cannot inject AppleScript.
pub fn post_notification(msg: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("/usr/bin/osascript")
            .args([
                "-e",
                "on run argv",
                "-e",
                "display notification (item 1 of argv) with title (item 2 of argv)",
                "-e",
                "end run",
                "--",
                msg,
                NOTIFY_TITLE,
            ])
            .output();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = msg;
}

/// `send-file`, with the environment and the notifier passed in for tests.
pub fn run_send_file_with(
    args: &[String],
    env_port: Option<&str>,
    notify: &dyn Fn(&str),
) -> Result<String, String> {
    let wants_notify = args
        .iter()
        .take_while(|a| a.as_str() != "--")
        .any(|a| a == "--notify");
    let result = parse_send_args(args).and_then(|opts| {
        let port = resolve_port(opts.port, env_port);
        send_files(&opts, port)
    });
    match &result {
        Ok(msg) if wants_notify => notify(msg),
        Err(e) if wants_notify => notify(&format!("Could not send to phone: {}", e)),
        _ => {}
    }
    result
}

pub fn run_send_file(args: &[String]) -> Result<(), String> {
    let env = std::env::var(PORT_ENV).ok();
    let msg = run_send_file_with(args, env.as_deref(), &post_notification)?;
    println!("{}", msg);
    Ok(())
}

// ---------------------------------------------------------------------------
// install-finder-service
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct InstallOpts {
    pub remove: bool,
    pub services_dir: PathBuf,
    pub agent_bin: Option<String>,
    pub no_refresh: bool,
    pub record_opt_out: bool,
    pub config_dir: PathBuf,
}

pub fn parse_install_args(args: &[String]) -> Result<InstallOpts, String> {
    let mut opts = InstallOpts {
        remove: false,
        services_dir: expand_home("~/Library/Services"),
        agent_bin: None,
        no_refresh: false,
        record_opt_out: false,
        config_dir: default_config_dir(),
    };
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--remove" {
            opts.remove = true;
        } else if a == "--no-refresh" {
            opts.no_refresh = true;
        } else if a == "--record-opt-out" {
            opts.record_opt_out = true;
        } else if let Some(v) = flag_value(args, &mut i, "--services-dir")? {
            opts.services_dir = expand_home(&v);
        } else if let Some(v) = flag_value(args, &mut i, "--config-dir")? {
            opts.config_dir = expand_home(&v);
        } else if let Some(v) = flag_value(args, &mut i, "--agent-bin")? {
            if v.trim().is_empty() {
                return Err("--agent-bin needs a path".to_string());
            }
            opts.agent_bin = Some(expand_home(&v).to_string_lossy().into_owned());
        } else {
            return Err(format!(
                "unknown argument {:?} for install-finder-service (want --remove, \
                 --services-dir, --agent-bin, --no-refresh, --record-opt-out, --config-dir)",
                a
            ));
        }
        i += 1;
    }
    Ok(opts)
}

pub fn bundle_path(services_dir: &Path) -> PathBuf {
    services_dir.join(format!("{}.workflow", SERVICE_NAME))
}

pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

const PLIST_HEADER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
"#;

pub fn info_plist() -> String {
    format!(
        r#"{PLIST_HEADER}<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en_US</string>
	<key>CFBundleIdentifier</key>
	<string>{SERVICE_BUNDLE_ID}</string>
	<key>CFBundleName</key>
	<string>{SERVICE_NAME}</string>
	<key>CFBundleShortVersionString</key>
	<string>1.0</string>
	<key>NSServices</key>
	<array>
		<dict>
			<key>NSMenuItem</key>
			<dict>
				<key>default</key>
				<string>{SERVICE_NAME}</string>
			</dict>
			<key>NSMessage</key>
			<string>runWorkflowAsService</string>
			<key>NSSendFileTypes</key>
			<array>
				<string>public.data</string>
			</array>
		</dict>
	</array>
</dict>
</plist>
"#
    )
}

/// The zsh script the Quick Action runs, with the selected files as "$@".
pub fn service_script(agent_bin: Option<&str>) -> String {
    let mut s =
        String::from("# Generated by vitruvian-remote-agent install-finder-service.\nAGENT=\"\"\n");
    s.push_str("for candidate in \\\n");
    if let Some(bin) = agent_bin {
        s.push_str(&format!("  {} \\\n", shell_quote(bin)));
    }
    for c in AGENT_CANDIDATES {
        s.push_str(&format!("  \"{}\" \\\n", c));
    }
    s.push_str("  ; do\n");
    s.push_str("  if [ -x \"$candidate\" ]; then AGENT=\"$candidate\"; break; fi\ndone\n");
    s.push_str("if [ -z \"$AGENT\" ]; then\n");
    s.push_str(
        "  /usr/bin/osascript -e 'on run argv' \
         -e 'display notification (item 1 of argv) with title (item 2 of argv)' \
         -e 'end run' -- \
         \"vitruvian-remote-agent was not found. Install Vitruvian Remote and try again.\" \
         \"Vitruvian Remote\"\n",
    );
    s.push_str("  exit 1\nfi\n");
    s.push_str("exec \"$AGENT\" send-file --notify \"$@\"\n");
    s
}

pub fn document_wflow(agent_bin: Option<&str>) -> String {
    let script = xml_escape(&service_script(agent_bin));
    format!(
        r#"{PLIST_HEADER}<dict>
	<key>AMApplicationBuild</key>
	<string>523</string>
	<key>AMApplicationVersion</key>
	<string>2.10</string>
	<key>AMDocumentVersion</key>
	<string>2</string>
	<key>actions</key>
	<array>
		<dict>
			<key>action</key>
			<dict>
				<key>AMAccepts</key>
				<dict>
					<key>Container</key>
					<string>List</string>
					<key>Optional</key>
					<true/>
					<key>Types</key>
					<array>
						<string>com.apple.cocoa.path</string>
					</array>
				</dict>
				<key>AMActionVersion</key>
				<string>2.0.3</string>
				<key>AMApplication</key>
				<array>
					<string>Automator</string>
				</array>
				<key>AMParameterProperties</key>
				<dict>
					<key>COMMAND_STRING</key>
					<dict/>
					<key>CheckedForUserDefaultShell</key>
					<dict/>
					<key>inputMethod</key>
					<dict/>
					<key>shell</key>
					<dict/>
					<key>source</key>
					<dict/>
				</dict>
				<key>AMProvides</key>
				<dict>
					<key>Container</key>
					<string>List</string>
					<key>Types</key>
					<array>
						<string>com.apple.cocoa.string</string>
					</array>
				</dict>
				<key>ActionBundlePath</key>
				<string>/System/Library/Automator/Run Shell Script.action</string>
				<key>ActionName</key>
				<string>Run Shell Script</string>
				<key>ActionParameters</key>
				<dict>
					<key>COMMAND_STRING</key>
					<string>{script}</string>
					<key>CheckedForUserDefaultShell</key>
					<true/>
					<key>inputMethod</key>
					<integer>1</integer>
					<key>shell</key>
					<string>/bin/zsh</string>
					<key>source</key>
					<string></string>
				</dict>
				<key>BundleIdentifier</key>
				<string>com.apple.RunShellScript</string>
				<key>CFBundleVersion</key>
				<string>2.0.3</string>
				<key>CanShowSelectedItemsWhenRun</key>
				<false/>
				<key>CanShowWhenRun</key>
				<true/>
				<key>Category</key>
				<array>
					<string>AMCategoryUtilities</string>
				</array>
				<key>Class Name</key>
				<string>RunShellScriptAction</string>
				<key>InputUUID</key>
				<string>6F1F5D4E-2C3B-4A51-9E0B-7A1D2C3B4A51</string>
				<key>OutputUUID</key>
				<string>8A2B3C4D-5E6F-4A7B-8C9D-0E1F2A3B4C5D</string>
				<key>UUID</key>
				<string>1B2C3D4E-5F6A-4B7C-8D9E-0F1A2B3C4D5E</string>
				<key>UnlocalizedApplications</key>
				<array>
					<string>Automator</string>
				</array>
				<key>isViewVisible</key>
				<integer>1</integer>
			</dict>
			<key>isViewVisible</key>
			<integer>1</integer>
		</dict>
	</array>
	<key>connectors</key>
	<dict/>
	<key>workflowMetaData</key>
	<dict>
		<key>serviceApplicationBundleID</key>
		<string></string>
		<key>serviceInputTypeIdentifier</key>
		<string>com.apple.Automator.fileSystemObject</string>
		<key>serviceOutputTypeIdentifier</key>
		<string>com.apple.Automator.nothing</string>
		<key>serviceProcessesInput</key>
		<integer>0</integer>
		<key>workflowTypeIdentifier</key>
		<string>com.apple.Automator.servicesMenu</string>
	</dict>
</dict>
</plist>
"#
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallOutcome {
    Installed,
    Updated,
    Unchanged,
    Removed,
    AlreadyAbsent,
}

fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{}", std::process::id(), nanos)
}

fn remove_path(p: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(p),
        Ok(_) => fs::remove_file(p),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Builds the bundle in a hidden sibling, then swaps it in, so Finder never
/// sees a half-written workflow.
fn write_bundle(target: &Path, info: &[u8], wflow: &[u8]) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", target.display()))?;
    fs::create_dir_all(parent).map_err(|e| format!("create {}: {}", parent.display(), e))?;
    let suffix = unique_suffix();
    let tmp = parent.join(format!(".{}.workflow.tmp-{}", SERVICE_NAME, suffix));
    let build = || -> std::io::Result<()> {
        fs::create_dir_all(tmp.join("Contents"))?;
        fs::write(tmp.join("Contents").join("Info.plist"), info)?;
        fs::write(tmp.join("Contents").join("document.wflow"), wflow)?;
        Ok(())
    };
    if let Err(e) = build() {
        let _ = remove_path(&tmp);
        return Err(format!("write {}: {}", tmp.display(), e));
    }
    if fs::symlink_metadata(target).is_ok() {
        let old = parent.join(format!(".{}.workflow.old-{}", SERVICE_NAME, suffix));
        if let Err(e) = fs::rename(target, &old) {
            let _ = remove_path(&tmp);
            return Err(format!("move aside {}: {}", target.display(), e));
        }
        if let Err(e) = fs::rename(&tmp, target) {
            let _ = fs::rename(&old, target);
            let _ = remove_path(&tmp);
            return Err(format!("install {}: {}", target.display(), e));
        }
        let _ = remove_path(&old);
    } else if let Err(e) = fs::rename(&tmp, target) {
        let _ = remove_path(&tmp);
        return Err(format!("install {}: {}", target.display(), e));
    }
    Ok(())
}

fn refresh_services() {
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("/System/Library/CoreServices/pbs")
            .arg("-update")
            .output();
    }
}

pub fn install_finder_service(opts: &InstallOpts) -> Result<InstallOutcome, String> {
    let target = bundle_path(&opts.services_dir);
    let marker = opts.config_dir.join(OPT_OUT_MARKER);
    let outcome = if opts.remove {
        let existed = fs::symlink_metadata(&target).is_ok();
        remove_path(&target).map_err(|e| format!("remove {}: {}", target.display(), e))?;
        if opts.record_opt_out {
            fs::create_dir_all(&opts.config_dir)
                .map_err(|e| format!("create {}: {}", opts.config_dir.display(), e))?;
            fs::write(&marker, b"removed by install-finder-service --remove\n")
                .map_err(|e| format!("write {}: {}", marker.display(), e))?;
        }
        if existed {
            InstallOutcome::Removed
        } else {
            InstallOutcome::AlreadyAbsent
        }
    } else {
        let info = info_plist();
        let wflow = document_wflow(opts.agent_bin.as_deref());
        let contents = target.join("Contents");
        let cur_info = fs::read(contents.join("Info.plist")).ok();
        let cur_wflow = fs::read(contents.join("document.wflow")).ok();
        let outcome = if cur_info.as_deref() == Some(info.as_bytes())
            && cur_wflow.as_deref() == Some(wflow.as_bytes())
        {
            InstallOutcome::Unchanged
        } else {
            let existed = fs::symlink_metadata(&target).is_ok();
            write_bundle(&target, info.as_bytes(), wflow.as_bytes())?;
            if existed {
                InstallOutcome::Updated
            } else {
                InstallOutcome::Installed
            }
        };
        remove_path(&marker).map_err(|e| format!("remove {}: {}", marker.display(), e))?;
        outcome
    };
    if !opts.no_refresh {
        refresh_services();
    }
    Ok(outcome)
}

pub fn run_install_finder_service(args: &[String]) -> Result<(), String> {
    let opts = parse_install_args(args)?;
    let outcome = install_finder_service(&opts)?;
    let target = bundle_path(&opts.services_dir);
    let msg = match outcome {
        InstallOutcome::Installed => format!("installed {}", target.display()),
        InstallOutcome::Updated => format!("updated {}", target.display()),
        InstallOutcome::Unchanged => format!("{} is already up to date", target.display()),
        InstallOutcome::Removed => format!("removed {}", target.display()),
        InstallOutcome::AlreadyAbsent => format!("{} was not installed", target.display()),
    };
    println!("{}", msg);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    /// A unique scratch directory, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("vr-finder-{}-{}", name, unique_suffix()));
            fs::create_dir_all(&dir).unwrap();
            TempDir(fs::canonicalize(&dir).unwrap())
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[derive(Debug, Clone)]
    struct Captured {
        request_line: String,
        headers: Vec<(String, String)>,
        body: String,
    }

    impl Captured {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        }
    }

    /// Answers `responses.len()` requests in order and records each one.
    fn mock_server(
        responses: Vec<(u16, String)>,
    ) -> (u16, Arc<Mutex<Vec<Captured>>>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        let handle = thread::spawn(move || {
            for (status, body) in responses {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                reader.read_line(&mut request_line).unwrap();
                let mut headers = Vec::new();
                let mut len = 0usize;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let t = line.trim_end_matches(['\r', '\n']);
                    if t.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = t.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            len = v.trim().parse().unwrap();
                        }
                        headers.push((k.trim().to_string(), v.trim().to_string()));
                    }
                }
                let mut buf = vec![0u8; len];
                reader.read_exact(&mut buf).unwrap();
                seen2.lock().unwrap().push(Captured {
                    request_line: request_line.trim().to_string(),
                    headers,
                    body: String::from_utf8(buf).unwrap(),
                });
                let mut w = stream;
                let resp = format!(
                    "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status,
                    body.len(),
                    body
                );
                w.write_all(resp.as_bytes()).unwrap();
                w.flush().unwrap();
            }
        });
        (port, seen, handle)
    }

    fn setup_config(dir: &Path, token: &str) -> PathBuf {
        let cfg = dir.join("config");
        fs::create_dir_all(&cfg).unwrap();
        fs::write(cfg.join("token"), token).unwrap();
        cfg
    }

    fn make_file(dir: &Path, name: &str) -> PathBuf {
        let p = dir.join(name);
        fs::write(&p, b"hello").unwrap();
        fs::canonicalize(p).unwrap()
    }

    fn body_path(c: &Captured) -> String {
        let v = JsonValue::parse(&c.body).unwrap();
        assert_eq!(v.get_str("kind"), "file");
        v.get_str("path").to_string()
    }

    // ---- send-file -------------------------------------------------------

    #[test]
    fn single_file_send_posts_share_with_token_and_json() {
        let t = TempDir::new("single");
        let cfg = setup_config(t.path(), "sekret-token\n");
        let f = make_file(t.path(), "photo.jpg");
        let (port, seen, h) = mock_server(vec![(200, r#"{"ok":true}"#.into())]);
        let args = vec![
            "--config-dir".into(),
            cfg.to_string_lossy().into_owned(),
            "--port".into(),
            port.to_string(),
            f.to_string_lossy().into_owned(),
        ];
        let msg = run_send_file_with(&args, None, &|_| panic!("no --notify")).unwrap();
        h.join().unwrap();
        assert_eq!(msg, "Sent photo.jpg to phone");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].request_line, "POST /v1/phone/share HTTP/1.1");
        assert_eq!(seen[0].header("Authorization"), Some("Bearer sekret-token"));
        assert_eq!(seen[0].header("Content-Type"), Some("application/json"));
        assert_eq!(body_path(&seen[0]), f.to_string_lossy());
    }

    #[test]
    fn multi_file_send_with_awkward_names_escapes_json() {
        let t = TempDir::new("multi");
        let cfg = setup_config(t.path(), "tok");
        let names = [
            "my file.txt",
            "say \"hi\" & 'bye'.txt",
            "ünïcødé 📷.png",
            "back\\slash.txt",
            "new\nline.txt",
        ];
        let files: Vec<PathBuf> = names.iter().map(|n| make_file(t.path(), n)).collect();
        let (port, seen, h) = mock_server(names.iter().map(|_| (200, "{}".to_string())).collect());
        let mut args = vec![
            format!("--config-dir={}", cfg.display()),
            format!("--port={}", port),
        ];
        args.extend(files.iter().map(|f| f.to_string_lossy().into_owned()));
        let msg = run_send_file_with(&args, None, &|_| {}).unwrap();
        h.join().unwrap();
        assert_eq!(msg, format!("Sent {} files to phone", names.len()));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), names.len());
        for (c, f) in seen.iter().zip(&files) {
            assert_eq!(body_path(c), f.to_string_lossy());
            assert!(
                !c.body.contains('\n'),
                "raw newline leaked into JSON: {}",
                c.body
            );
        }
    }

    #[test]
    fn env_port_is_used_when_flag_absent() {
        let t = TempDir::new("envport");
        let cfg = setup_config(t.path(), "tok");
        let f = make_file(t.path(), "a.txt");
        let (port, seen, h) = mock_server(vec![(200, "{}".into())]);
        let args = vec![
            "--config-dir".into(),
            cfg.to_string_lossy().into_owned(),
            f.to_string_lossy().into_owned(),
        ];
        run_send_file_with(&args, Some(&port.to_string()), &|_| {}).unwrap();
        h.join().unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn resolve_port_precedence() {
        assert_eq!(resolve_port(Some(9000), Some("9100")), 9000);
        assert_eq!(resolve_port(None, Some("9100")), 9100);
        assert_eq!(resolve_port(None, Some("0")), 7411);
        assert_eq!(resolve_port(None, Some("nope")), 7411);
        assert_eq!(resolve_port(None, Some("70000")), 7411);
        assert_eq!(resolve_port(None, None), 7411);
    }

    #[test]
    fn http_json_error_is_propagated() {
        let t = TempDir::new("jsonerr");
        let cfg = setup_config(t.path(), "tok");
        let f = make_file(t.path(), "a.txt");
        let (port, _, h) = mock_server(vec![(503, r#"{"error":"no phone linked"}"#.into())]);
        let opts = SendOpts {
            config_dir: cfg,
            port: None,
            notify: false,
            paths: vec![f.to_string_lossy().into_owned()],
        };
        let err = send_files(&opts, port).unwrap_err();
        h.join().unwrap();
        assert!(err.contains("HTTP 503: no phone linked"), "{}", err);
        assert!(err.contains("a.txt"), "{}", err);
    }

    #[test]
    fn http_non_json_error_is_propagated() {
        let t = TempDir::new("texterr");
        let cfg = setup_config(t.path(), "tok");
        let f = make_file(t.path(), "a.txt");
        let (port, _, h) = mock_server(vec![(401, "  unauthorized \n".into())]);
        let opts = SendOpts {
            config_dir: cfg,
            port: None,
            notify: false,
            paths: vec![f.to_string_lossy().into_owned()],
        };
        let err = send_files(&opts, port).unwrap_err();
        h.join().unwrap();
        assert!(err.contains("HTTP 401: unauthorized"), "{}", err);
    }

    #[test]
    fn describe_http_error_variants() {
        assert_eq!(
            describe_http_error(400, br#"{"error":"bad"}"#),
            "HTTP 400: bad"
        );
        assert_eq!(
            describe_http_error(400, br#"{"message":"msg"}"#),
            "HTTP 400: msg"
        );
        assert_eq!(
            describe_http_error(500, br#"{"error":""}"#),
            r#"HTTP 500: {"error":""}"#
        );
        assert_eq!(describe_http_error(502, b""), "HTTP 502");
        assert_eq!(describe_http_error(500, b"boom"), "HTTP 500: boom");
    }

    #[test]
    fn unreachable_agent_is_actionable() {
        // Bind then drop to get a port nobody is listening on.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let t = TempDir::new("unreach");
        let cfg = setup_config(t.path(), "tok");
        let f = make_file(t.path(), "a.txt");
        let opts = SendOpts {
            config_dir: cfg,
            port: None,
            notify: false,
            paths: vec![f.to_string_lossy().into_owned()],
        };
        let err = send_files(&opts, port).unwrap_err();
        assert!(err.contains("is it running?"), "{}", err);
    }

    #[test]
    fn missing_and_empty_token_rejected() {
        let t = TempDir::new("token");
        let f = make_file(t.path(), "a.txt");
        let cfg = t.path().join("nocfg");
        let opts = SendOpts {
            config_dir: cfg.clone(),
            port: None,
            notify: false,
            paths: vec![f.to_string_lossy().into_owned()],
        };
        let err = send_files(&opts, 1).unwrap_err();
        assert!(err.contains("no agent token"), "{}", err);

        fs::create_dir_all(&cfg).unwrap();
        fs::write(cfg.join("token"), "  \n").unwrap();
        let err = send_files(&opts, 1).unwrap_err();
        assert!(err.contains("is empty"), "{}", err);
    }

    #[test]
    fn directory_missing_and_special_files_rejected() {
        let t = TempDir::new("reject");
        let err = validate_file(&t.path().to_string_lossy()).unwrap_err();
        assert!(err.contains("folder"), "{}", err);
        let missing = t.path().join("nope \"x\".txt");
        let err = validate_file(&missing.to_string_lossy()).unwrap_err();
        assert!(err.contains("cannot send"), "{}", err);
        #[cfg(unix)]
        {
            let err = validate_file("/dev/null").unwrap_err();
            assert!(err.contains("not a regular file"), "{}", err);
        }
        // A bad file aborts before anything is sent (no server needed).
        let cfg = setup_config(t.path(), "tok");
        let good = make_file(t.path(), "good.txt");
        let opts = SendOpts {
            config_dir: cfg,
            port: None,
            notify: false,
            paths: vec![
                good.to_string_lossy().into_owned(),
                missing.to_string_lossy().into_owned(),
            ],
        };
        assert!(send_files(&opts, 1).unwrap_err().contains("cannot send"));
    }

    #[test]
    fn notify_reports_success_and_failure() {
        let t = TempDir::new("notify");
        let cfg = setup_config(t.path(), "tok");
        let f = make_file(t.path(), "photo.jpg");
        let (port, _, h) = mock_server(vec![(200, "{}".into())]);
        let got = RefCell::new(Vec::<String>::new());
        let args = vec![
            "--notify".into(),
            format!("--config-dir={}", cfg.display()),
            "--port".into(),
            port.to_string(),
            f.to_string_lossy().into_owned(),
        ];
        run_send_file_with(&args, None, &|m| got.borrow_mut().push(m.to_string())).unwrap();
        h.join().unwrap();
        assert_eq!(*got.borrow(), vec!["Sent photo.jpg to phone".to_string()]);

        got.borrow_mut().clear();
        let args = vec![
            "--notify".into(),
            "--config-dir".into(),
            cfg.to_string_lossy().into_owned(),
            t.path().to_string_lossy().into_owned(),
        ];
        let err =
            run_send_file_with(&args, None, &|m| got.borrow_mut().push(m.to_string())).unwrap_err();
        assert_eq!(got.borrow().len(), 1);
        assert!(got.borrow()[0].starts_with("Could not send to phone: "));
        assert!(got.borrow()[0].contains(&err));

        // `--notify` after `--` is a filename, not the flag.
        got.borrow_mut().clear();
        let dash_notify = make_file(t.path(), "--notify");
        let (port2, _, h2) = mock_server(vec![(200, "{}".into())]);
        let args = vec![
            format!("--config-dir={}", cfg.display()),
            "--port".into(),
            port2.to_string(),
            "--".into(),
            dash_notify.to_string_lossy().into_owned(),
        ];
        let msg =
            run_send_file_with(&args, None, &|m| got.borrow_mut().push(m.to_string())).unwrap();
        h2.join().unwrap();
        assert_eq!(msg, "Sent --notify to phone");
        assert!(
            got.borrow().is_empty(),
            "expected no notification, got {:?}",
            *got.borrow()
        );
    }

    #[test]
    fn parse_send_args_flags_and_errors() {
        let o = parse_send_args(&s(&[
            "--notify",
            "--port",
            "8000",
            "--config-dir",
            "/tmp/c",
            "a",
            "b",
        ]))
        .unwrap();
        assert!(o.notify);
        assert_eq!(o.port, Some(8000));
        assert_eq!(o.config_dir, PathBuf::from("/tmp/c"));
        assert_eq!(o.paths, s(&["a", "b"]));

        let o = parse_send_args(&s(&[
            "--port=8001",
            "--config-dir=/x",
            "--",
            "--weird",
            "-",
        ]))
        .unwrap();
        assert_eq!(o.port, Some(8001));
        assert_eq!(o.paths, s(&["--weird", "-"]));
        assert!(!o.notify);

        assert!(parse_send_args(&[]).unwrap_err().contains("usage"));
        assert!(parse_send_args(&s(&["--notify"]))
            .unwrap_err()
            .contains("usage"));
        assert!(parse_send_args(&s(&["--bogus", "a"]))
            .unwrap_err()
            .contains("unknown flag"));
        assert!(parse_send_args(&s(&["a", "--port"]))
            .unwrap_err()
            .contains("missing value for --port"));
        assert!(parse_send_args(&s(&["--config-dir"]))
            .unwrap_err()
            .contains("missing value"));
        assert!(parse_send_args(&s(&["--port", "0", "a"]))
            .unwrap_err()
            .contains("not a valid port"));
        assert!(parse_send_args(&s(&["--port=abc", "a"]))
            .unwrap_err()
            .contains("not a valid port"));
    }

    #[test]
    fn share_body_escapes() {
        let b = share_body(Path::new("/a/\"q\"\\b\nc ü"));
        let v = JsonValue::parse(&b).unwrap();
        assert_eq!(v.get_str("path"), "/a/\"q\"\\b\nc ü");
        assert_eq!(v.get_str("kind"), "file");
    }

    // ---- install-finder-service -----------------------------------------

    fn install_args(t: &TempDir, extra: &[&str]) -> Vec<String> {
        let mut a = vec![
            "--services-dir".to_string(),
            t.path().join("Services").to_string_lossy().into_owned(),
            format!("--config-dir={}", t.path().join("config").display()),
            "--no-refresh".to_string(),
        ];
        a.extend(extra.iter().map(|x| x.to_string()));
        a
    }

    fn install(t: &TempDir, extra: &[&str]) -> InstallOutcome {
        let opts = parse_install_args(&install_args(t, extra)).unwrap();
        install_finder_service(&opts).unwrap()
    }

    #[test]
    fn parse_install_args_flags_and_errors() {
        let o = parse_install_args(&s(&[
            "--remove",
            "--services-dir",
            "/s",
            "--agent-bin=/opt/agent",
            "--no-refresh",
            "--record-opt-out",
            "--config-dir",
            "/c",
        ]))
        .unwrap();
        assert!(o.remove && o.no_refresh && o.record_opt_out);
        assert_eq!(o.services_dir, PathBuf::from("/s"));
        assert_eq!(o.config_dir, PathBuf::from("/c"));
        assert_eq!(o.agent_bin.as_deref(), Some("/opt/agent"));

        let o = parse_install_args(&s(&["--services-dir=/t", "--agent-bin", "/b"])).unwrap();
        assert!(!o.remove && !o.no_refresh && !o.record_opt_out);
        assert_eq!(o.services_dir, PathBuf::from("/t"));
        assert_eq!(o.agent_bin.as_deref(), Some("/b"));

        let o = parse_install_args(&[]).unwrap();
        assert!(o.services_dir.ends_with("Library/Services"));
        assert!(o.agent_bin.is_none());

        assert!(parse_install_args(&s(&["--bogus"]))
            .unwrap_err()
            .contains("unknown argument"));
        assert!(parse_install_args(&s(&["stray"]))
            .unwrap_err()
            .contains("unknown argument"));
        assert!(parse_install_args(&s(&["--services-dir"]))
            .unwrap_err()
            .contains("missing value"));
        assert!(parse_install_args(&s(&["--agent-bin="]))
            .unwrap_err()
            .contains("needs a path"));
    }

    #[test]
    fn install_is_idempotent_and_updates_on_agent_bin_change() {
        let t = TempDir::new("install");
        let bundle = bundle_path(&t.path().join("Services"));
        assert_eq!(install(&t, &[]), InstallOutcome::Installed);
        let info = bundle.join("Contents/Info.plist");
        let wflow = bundle.join("Contents/document.wflow");
        assert_eq!(fs::read_to_string(&info).unwrap(), info_plist());
        assert_eq!(fs::read_to_string(&wflow).unwrap(), document_wflow(None));
        let mtime = fs::metadata(&wflow).unwrap().modified().unwrap();

        assert_eq!(install(&t, &[]), InstallOutcome::Unchanged);
        assert_eq!(fs::metadata(&wflow).unwrap().modified().unwrap(), mtime);

        assert_eq!(
            install(&t, &["--agent-bin", "/opt/my agent's/bin"]),
            InstallOutcome::Updated
        );
        let w = fs::read_to_string(&wflow).unwrap();
        assert_eq!(w, document_wflow(Some("/opt/my agent's/bin")));
        assert!(
            w.contains("&apos;/opt/my agent&apos;\\&apos;&apos;s/bin&apos;"),
            "{}",
            w
        );
        assert_eq!(
            install(&t, &["--agent-bin", "/opt/my agent's/bin"]),
            InstallOutcome::Unchanged
        );

        // No temp or old siblings are left behind.
        let leftovers: Vec<_> = fs::read_dir(t.path().join("Services"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(leftovers, vec![format!("{}.workflow", SERVICE_NAME)]);
    }

    #[test]
    fn install_repairs_a_corrupted_bundle() {
        let t = TempDir::new("repair");
        install(&t, &[]);
        let wflow = bundle_path(&t.path().join("Services")).join("Contents/document.wflow");
        fs::write(&wflow, "garbage").unwrap();
        assert_eq!(install(&t, &[]), InstallOutcome::Updated);
        assert_eq!(fs::read_to_string(&wflow).unwrap(), document_wflow(None));
    }

    #[test]
    fn remove_only_touches_our_bundle_and_handles_absent() {
        let t = TempDir::new("remove");
        let services = t.path().join("Services");
        assert_eq!(install(&t, &["--remove"]), InstallOutcome::AlreadyAbsent);
        install(&t, &[]);
        let other = services.join("Someone Else.workflow");
        fs::create_dir_all(&other).unwrap();
        assert_eq!(install(&t, &["--remove"]), InstallOutcome::Removed);
        assert!(!bundle_path(&services).exists());
        assert!(other.exists());
        assert!(!t.path().join("config").join(OPT_OUT_MARKER).exists());
    }

    #[test]
    fn opt_out_marker_recorded_and_cleared() {
        let t = TempDir::new("optout");
        let marker = t.path().join("config").join(OPT_OUT_MARKER);
        install(&t, &[]);
        assert_eq!(
            install(&t, &["--remove", "--record-opt-out"]),
            InstallOutcome::Removed
        );
        assert!(marker.exists());
        // Recorded even when nothing was installed.
        fs::remove_file(&marker).unwrap();
        assert_eq!(
            install(&t, &["--remove", "--record-opt-out"]),
            InstallOutcome::AlreadyAbsent
        );
        assert!(marker.exists());
        assert_eq!(install(&t, &[]), InstallOutcome::Installed);
        assert!(!marker.exists());
    }

    /// Minimal well-formedness check: every element closes in order.
    fn assert_balanced_xml(xml: &str) {
        let mut stack: Vec<String> = Vec::new();
        let mut rest = xml;
        while let Some(start) = rest.find('<') {
            let end = rest[start..].find('>').expect("unterminated tag") + start;
            let tag = &rest[start + 1..end];
            rest = &rest[end + 1..];
            if tag.starts_with('?') || tag.starts_with('!') || tag.ends_with('/') {
                continue;
            }
            if let Some(name) = tag.strip_prefix('/') {
                assert_eq!(stack.pop().as_deref(), Some(name), "mismatched </{}>", name);
            } else {
                stack.push(tag.split_whitespace().next().unwrap().to_string());
            }
        }
        assert!(stack.is_empty(), "unclosed: {:?}", stack);
        assert!(!rest.contains('<'));
    }

    #[test]
    fn plists_are_well_formed_and_carry_required_keys() {
        let info = info_plist();
        assert_balanced_xml(&info);
        for needle in [
            "<key>CFBundleIdentifier</key>\n\t<string>com.vitruviansoftware.remote.services.sendFile</string>",
            "<key>NSServices</key>",
            "<key>default</key>\n\t\t\t\t<string>Send File via Vitruvian Remote</string>",
            "<key>NSMessage</key>\n\t\t\t<string>runWorkflowAsService</string>",
            "<key>NSSendFileTypes</key>\n\t\t\t<array>\n\t\t\t\t<string>public.data</string>",
        ] {
            assert!(info.contains(needle), "Info.plist missing {:?}", needle);
        }
        for forbidden in ["NSBackgroundColorName", "NSIconName"] {
            assert!(
                !info.contains(forbidden),
                "Info.plist must not contain Quick Action key {:?}",
                forbidden
            );
        }
        let nasty = "/x/<&>\"'$(rm -rf ~)`id`/agent";
        let w = document_wflow(Some(nasty));
        assert_balanced_xml(&w);
        for needle in [
            "<key>workflowTypeIdentifier</key>\n\t\t<string>com.apple.Automator.servicesMenu</string>",
            "<key>serviceInputTypeIdentifier</key>\n\t\t<string>com.apple.Automator.fileSystemObject</string>",
            "<key>inputMethod</key>\n\t\t\t\t\t<integer>1</integer>",
            "<key>shell</key>\n\t\t\t\t\t<string>/bin/zsh</string>",
            "<string>com.apple.RunShellScript</string>",
        ] {
            assert!(w.contains(needle), "document.wflow missing {:?}", needle);
        }
        for forbidden in ["presentationMode", "systemImageName"] {
            assert!(
                !w.contains(forbidden),
                "document.wflow must not contain Quick Action key {:?}",
                forbidden
            );
        }
        assert!(!w.contains(nasty));
    }

    #[test]
    fn script_resolves_agents_in_order() {
        let script = service_script(Some("/opt/custom agent"));
        let mut needles = vec!["'/opt/custom agent'".to_string()];
        needles.extend(AGENT_CANDIDATES.iter().map(|c| format!("\"{}\"", c)));
        let idx: Vec<usize> = needles
            .iter()
            .map(|n| {
                script
                    .find(n.as_str())
                    .unwrap_or_else(|| panic!("missing {}", n))
            })
            .collect();
        assert!(
            idx.windows(2).all(|w| w[0] < w[1]),
            "out of order: {:?}",
            idx
        );
        assert!(script.contains("[ -x \"$candidate\" ]"));
        assert!(script.contains("\"$AGENT\" send-file --notify \"$@\""));
        assert!(
            script.contains("display notification (item 1 of argv) with title (item 2 of argv)")
        );
        assert!(script.contains("exit 1"));
        assert!(!service_script(None).contains("custom"));
    }

    #[cfg(target_os = "macos")]
    fn plutil(args: &[&str]) -> (bool, String) {
        let out = Command::new("/usr/bin/plutil").args(args).output().unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn plutil_lints_and_round_trips_the_script() {
        let t = TempDir::new("plutil");
        let nasty = "/x/<&>\"'$(id)`id` ü/agent";
        install(&t, &["--agent-bin", nasty]);
        let contents = bundle_path(&t.path().join("Services")).join("Contents");
        let info = contents.join("Info.plist").to_string_lossy().into_owned();
        let wflow = contents
            .join("document.wflow")
            .to_string_lossy()
            .into_owned();
        assert!(plutil(&["-lint", &info]).0);
        assert!(plutil(&["-lint", &wflow]).0);
        let (ok, msg) = plutil(&[
            "-extract",
            "NSServices.0.NSMessage",
            "raw",
            "-o",
            "-",
            &info,
        ]);
        assert!(ok);
        assert_eq!(msg.trim_end(), "runWorkflowAsService");
        let (ok, script) = plutil(&[
            "-extract",
            "actions.0.action.ActionParameters.COMMAND_STRING",
            "raw",
            "-o",
            "-",
            &wflow,
        ]);
        assert!(ok);
        assert_eq!(
            script.trim_end_matches('\n'),
            service_script(Some(nasty)).trim_end_matches('\n')
        );
    }

    /// Runs the generated script under zsh with a fake HOME and fake agents
    /// that echo which one ran and each argument.
    #[cfg(target_os = "macos")]
    #[test]
    fn generated_script_picks_the_first_executable_agent() {
        use std::os::unix::fs::PermissionsExt;
        let t = TempDir::new("zsh");
        let home = t.path().join("home");
        let fake = |p: &Path, label: &str| {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(
                p,
                format!(
                    "#!/bin/sh\necho {}\nfor a in \"$@\"; do echo \"[$a]\"; done\n",
                    label
                ),
            )
            .unwrap();
            fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
        };
        let tools = home.join("Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.remote/bin/vitruvian-remote-agent");
        let local = home.join(".local/bin/vitruvian-remote-agent");
        let custom = t.path().join("custom dir/agent");
        fake(&tools, "tools");
        fake(&local, "local");
        fake(&custom, "custom");
        let not_exec = t.path().join("not-exec");
        fs::write(&not_exec, "#!/bin/sh\necho wrong\n").unwrap();

        let run = |agent_bin: Option<&str>| -> String {
            let out = Command::new("/bin/zsh")
                .arg("-c")
                .arg(service_script(agent_bin))
                .arg("zsh")
                .arg("/tmp/a file.txt")
                .arg("b\"q.txt")
                .env("HOME", &home)
                .output()
                .unwrap();
            assert!(out.status.success(), "{:?}", out);
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let custom_s = custom.to_string_lossy().into_owned();
        assert_eq!(
            run(Some(&custom_s)),
            "custom\n[send-file]\n[--notify]\n[/tmp/a file.txt]\n[b\"q.txt]\n"
        );
        assert!(run(Some(&not_exec.to_string_lossy())).starts_with("tools\n"));
        assert!(run(None).starts_with("tools\n"));
        fs::remove_file(&tools).unwrap();
        if !Path::new(AGENT_CANDIDATES[1]).exists() {
            assert!(run(None).starts_with("local\n"));
        }
    }
}
