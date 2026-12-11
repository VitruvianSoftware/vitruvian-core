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

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use vitruvian_remote_macagent_metrics::json::{JsonMap, JsonValue};

use crate::http_util::{http_request, MAX_REQUEST_BODY};
use crate::pair::{default_config_dir, expand_home, Store};
use crate::permission::{DECISION_ALLOW, DECISION_DENY, DEFAULT_DENY_MESSAGE};

pub const HOOK_BINARY_NAME: &str = "vitruvian-remote-agent";
pub const HOOK_VERB: &str = "permission-hook";
pub const HOOK_TIMEOUT_SECONDS: i64 = 150;
pub const HOOK_CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
pub const HOOK_TOTAL_TIMEOUT: Duration = Duration::from_secs(145);
/// The `PostToolUse` entries only report a finished call; Claude waits for
/// them, so they must be quick.
pub const SETTLE_TIMEOUT_SECONDS: i64 = 5;
pub const HOOK_SETTLE_TIMEOUT: Duration = Duration::from_secs(2);
/// A finished call's hook input carries the tool's whole response, which can
/// be large; only the call itself is sent on.
const SETTLE_INPUT_MAX: usize = 32 << 20;

pub fn permission_hook_output(
    mut stdin: impl Read,
    base_url: &str,
    token: &str,
) -> Option<Vec<u8>> {
    if token.is_empty() {
        return None;
    }
    let mut input = Vec::new();
    if stdin
        .by_ref()
        .take((SETTLE_INPUT_MAX + 1) as u64)
        .read_to_end(&mut input)
        .is_err()
    {
        return None;
    }
    let parsed = JsonValue::parse_bytes(&input).ok()?;
    let base = base_url.trim_end_matches('/');
    if SETTLE_EVENTS.contains(&parsed.get_str("hook_event_name")) {
        report_settled(&parsed, base, token);
        return None;
    }
    if input.len() > MAX_REQUEST_BODY {
        return None;
    }
    // The questions endpoint answers every kind of Claude question. A helper
    // that predates it (still running after an update) answers 404; the old
    // permission endpoint then handles permission questions as before.
    let first = post_hook(&format!("{base}/v1/claude/questions/ask"), token, &input)?;
    let (status, mut body) = if first.0 == 404 {
        post_hook(&format!("{base}/v1/claude/permission/ask"), token, &input)?
    } else {
        first
    };
    if body.len() > MAX_REQUEST_BODY {
        body.truncate(MAX_REQUEST_BODY);
    }
    if status != 200 {
        return None;
    }
    let reply = JsonValue::parse_bytes(&body).ok()?;
    if let Some(out) = reply.get("output") {
        // Built by the helper from its stored copy of the question; printed
        // as-is. Only an object is a hook output.
        out.as_object()?;
        let mut line = out.to_json_string();
        line.push('\n');
        return Some(line.into_bytes());
    }
    let decision = reply.get_opt_str("decision")?;
    let mut dec_map = JsonMap::new();
    match decision.as_str() {
        DECISION_ALLOW => {
            dec_map.insert(
                "behavior".to_string(),
                JsonValue::String(DECISION_ALLOW.to_string()),
            );
        }
        DECISION_DENY => {
            let raw_msg = reply.get_str("message").trim();
            let msg = if raw_msg.is_empty() {
                DEFAULT_DENY_MESSAGE.to_string()
            } else {
                raw_msg.to_string()
            };
            dec_map.insert(
                "behavior".to_string(),
                JsonValue::String(DECISION_DENY.to_string()),
            );
            dec_map.insert("message".to_string(), JsonValue::String(msg));
        }
        _ => return None,
    }

    let mut spec_map = JsonMap::new();
    spec_map.insert(
        "hookEventName".to_string(),
        JsonValue::String("PermissionRequest".to_string()),
    );
    spec_map.insert("decision".to_string(), JsonValue::Object(dec_map));

    let mut root_map = JsonMap::new();
    root_map.insert(
        "hookSpecificOutput".to_string(),
        JsonValue::Object(spec_map),
    );

    let mut out = JsonValue::Object(root_map).to_json_string();
    out.push('\n');
    Some(out.into_bytes())
}

pub fn is_loopback_url(url: &str) -> bool {
    ["http://127.0.0.1:", "http://localhost:", "http://[::1]:"]
        .iter()
        .any(|p| url.starts_with(p))
}

/// Tells the helper a tool call finished (`PostToolUse`, `PostToolUseFailure`),
/// so it drops a question still parked for that call: it was answered on the
/// Mac. Prints nothing whatever happens; a helper without the endpoint
/// answers 404, which is fine.
fn report_settled(parsed: &JsonValue, base: &str, token: &str) {
    let mut m = JsonMap::new();
    for key in ["hook_event_name", "session_id", "tool_name"] {
        m.insert(
            key.to_string(),
            JsonValue::String(parsed.get_str(key).to_string()),
        );
    }
    m.insert(
        "tool_input".to_string(),
        parsed.get("tool_input").cloned().unwrap_or(JsonValue::Null),
    );
    let body = JsonValue::Object(m).to_json_string();
    if body.len() > MAX_REQUEST_BODY {
        return;
    }
    let _ = post_hook_within(
        &format!("{base}/v1/claude/questions/settled"),
        token,
        body.as_bytes(),
        HOOK_SETTLE_TIMEOUT,
    );
}

fn post_hook(url: &str, token: &str, input: &[u8]) -> Option<(u16, Vec<u8>)> {
    post_hook_within(url, token, input, HOOK_TOTAL_TIMEOUT)
}

fn post_hook_within(
    url: &str,
    token: &str,
    input: &[u8],
    timeout: Duration,
) -> Option<(u16, Vec<u8>)> {
    let auth = format!("Bearer {token}");
    let (status, _, body) = http_request(
        "POST",
        url,
        &[
            ("Content-Type", "application/json"),
            ("Authorization", &auth),
        ],
        Some(input),
        timeout,
    )
    .ok()?;
    Some((status, body))
}

/// The agent the hook talks to: its default listen address. (The Rust port
/// hard-coded port 9949 here while the agent listens on 7411, so every hook
/// call failed to connect and the phone never saw a prompt.)
pub fn hook_agent_url() -> String {
    format!("http://{}", crate::server::default_listen())
}

pub fn run_permission_hook(args: &[String], stdin: impl Read, mut stdout: impl Write) {
    let mut config_dir = PathBuf::new();
    let mut agent_url = String::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--config-dir" && i + 1 < args.len() {
            config_dir = PathBuf::from(&args[i + 1]);
            i += 2;
        } else if let Some(val) = args[i].strip_prefix("--config-dir=") {
            config_dir = PathBuf::from(val);
            i += 1;
        } else if args[i] == "--agent-url" && i + 1 < args.len() {
            agent_url = args[i + 1].clone();
            i += 2;
        } else {
            i += 1;
        }
    }
    // --agent-url points the hook at a second agent on another port (testing
    // beside a running one). Loopback only: the hook token goes with it.
    if !agent_url.is_empty() && !is_loopback_url(&agent_url) {
        return;
    }
    let tok_path = Store::new(config_dir).hook_token_path();
    let tok = match std::fs::read_to_string(tok_path) {
        Ok(s) => s.trim().to_string(),
        Err(_) => return,
    };
    let base = if agent_url.is_empty() {
        hook_agent_url()
    } else {
        agent_url
    };
    if let Some(out) = permission_hook_output(stdin, &base, &tok) {
        let _ = stdout.write_all(&out);
    }
}

pub fn run_install_claude_hook(args: &[String]) -> Result<(), String> {
    let mut remove = false;
    let mut settings = String::new();
    let mut config_dir = String::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--remove" => {
                remove = true;
                i += 1;
            }
            "--settings" if i + 1 < args.len() => {
                settings = args[i + 1].clone();
                i += 2;
            }
            "--config-dir" if i + 1 < args.len() => {
                config_dir = args[i + 1].clone();
                i += 2;
            }
            s if s.starts_with("--settings=") => {
                settings = s.trim_start_matches("--settings=").to_string();
                i += 1;
            }
            s if s.starts_with("--config-dir=") => {
                config_dir = s.trim_start_matches("--config-dir=").to_string();
                i += 1;
            }
            _ => i += 1,
        }
    }
    let path = if settings.is_empty() {
        default_claude_settings()
    } else {
        expand_home(&settings)
    };
    let cmd = hook_command_line_for_dir(&config_dir)?;
    let msg = install_claude_hook(&path, remove, &cmd)?;
    println!("{msg}");
    Ok(())
}

pub fn default_claude_settings() -> PathBuf {
    expand_home("~/.claude/settings.json")
}

pub fn tilde_path(p: &str) -> String {
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            let prefix = format!("{home}/");
            if let Some(rest) = p.strip_prefix(&prefix) {
                return format!("~/{rest}");
            }
        }
    }
    p.to_string()
}

pub fn hook_command_line() -> Result<String, String> {
    hook_command_line_for_dir("")
}

/// Where the developer install links its command: `~/.local/bin`, pointing
/// into `Vitruvian Remote Agent.app`.
pub const LOCAL_BIN_LINK: &str = "~/.local/bin/vitruvian-remote-agent";

/// The path the hook command names for the binary at `real` (canonical):
/// `link` when that link resolves to this very binary, otherwise `real`.
///
/// The developer install runs the agent from inside its app bundle and
/// links `~/.local/bin/vitruvian-remote-agent` to it. Naming the link keeps
/// the hook's text what a bare-binary install wrote before the bundle, so an
/// upgraded install still counts as "ours, exactly" (and gets repaired), and
/// the command stays short and unquoted.
pub fn hook_exe_path(real: &Path, link: &Path) -> PathBuf {
    match std::fs::canonicalize(link) {
        Ok(target) if target == real => link.to_path_buf(),
        _ => real.to_path_buf(),
    }
}

pub fn hook_command_line_for_dir(config_dir: &str) -> Result<String, String> {
    let exe =
        std::env::current_exe().map_err(|e| format!("cannot find this binary's path: {e}"))?;
    let real = std::fs::canonicalize(&exe).unwrap_or(exe);
    let shown = hook_exe_path(&real, &expand_home(LOCAL_BIN_LINK));
    Ok(format_hook_command(&shown.to_string_lossy(), config_dir))
}

pub fn format_hook_command(exe: &str, config_dir: &str) -> String {
    let base = format!("{} {}", shell_quote(exe), HOOK_VERB);
    let trimmed = config_dir.trim();
    if trimmed.is_empty() {
        return base;
    }
    let expanded = expand_home(trimmed);
    let cleaned = clean_path(&expanded);
    let def_cleaned = clean_path(&default_config_dir());
    if cleaned == def_cleaned {
        return base;
    }
    format!(
        "{base} --config-dir {}",
        shell_quote(&cleaned.to_string_lossy())
    )
}

fn clean_path(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    let trimmed = s.trim_end_matches('/');
    if trimmed.is_empty() {
        PathBuf::from("/")
    } else {
        PathBuf::from(trimmed)
    }
}

pub fn shell_quote(s: &str) -> String {
    let safe = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c));
    if safe {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}

pub fn is_our_hook(command: &str, ours: &str) -> bool {
    let c = command.trim();
    if c == ours {
        return true;
    }
    c.contains(HOOK_BINARY_NAME)
        && (c.ends_with(HOOK_VERB) || c.contains(&format!(" {HOOK_VERB} ")))
}

struct ClaudeSettingsFile {
    path: PathBuf,
    orig: Vec<u8>,
    existed: bool,
    perm: u32,
    settings: JsonMap,
    hooks: JsonMap,
}

/// The hook events our entry is installed for. `PermissionRequest` is the
/// switch: the feature is on when that entry is present. `Elicitation` (MCP
/// forms) is added and repaired whenever the feature is turned on.
pub const HOOK_EVENTS: &[&str] = &[
    "PermissionRequest",
    "Elicitation",
    "PostToolUse",
    "PostToolUseFailure",
];
pub const SWITCH_EVENT: &str = "PermissionRequest";
pub const FORMS_EVENT: &str = "Elicitation";
/// A tool call finished (succeeded or failed). Measured on Claude Code
/// 2.1.336: after an approval or answer on the Mac the waiting hook is left
/// running and these fire; after a Mac "No" or Escape the hook is killed and
/// neither fires.
pub const SETTLE_EVENTS: &[&str] = &["PostToolUse", "PostToolUseFailure"];

fn read_claude_settings(path: &Path) -> Result<ClaudeSettingsFile, String> {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut f = ClaudeSettingsFile {
        path: resolved.clone(),
        orig: Vec::new(),
        existed: false,
        perm: 0o600,
        settings: JsonMap::new(),
        hooks: JsonMap::new(),
    };

    match std::fs::read(&resolved) {
        Ok(orig) => {
            f.orig = orig;
            f.existed = true;
            #[cfg(unix)]
            if let Ok(meta) = std::fs::metadata(&resolved) {
                use std::os::unix::fs::PermissionsExt;
                f.perm = meta.permissions().mode() & 0o777;
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(format!(
                "cannot read {}; left it untouched: {e}",
                resolved.display()
            ))
        }
    }

    let trimmed_empty = f.orig.iter().all(|b| b.is_ascii_whitespace());
    if !trimmed_empty {
        let parsed = JsonValue::parse_bytes(&f.orig).map_err(|e| {
            format!(
                "{} is not a valid JSON object; left it untouched: {e}",
                resolved.display()
            )
        })?;
        match parsed {
            JsonValue::Object(m) => f.settings = m,
            _ => {
                return Err(format!(
                    "{} is not a valid JSON object; left it untouched: not an object",
                    resolved.display()
                ))
            }
        }
    }

    if let Some(v) = f.settings.get("hooks") {
        match v {
            JsonValue::Object(m) => f.hooks = m.clone(),
            _ => {
                return Err(format!(
                    r#"{}: "hooks" is not an object; left it untouched"#,
                    resolved.display()
                ))
            }
        }
    }

    // Each event's groups are checked where they are used (`groups`), so a
    // malformed Elicitation entry cannot hide a working PermissionRequest one.
    Ok(f)
}

/// Whether the feature is on: our `PermissionRequest` entry is present.
pub fn claude_hook_installed(path: &Path, ours: &str) -> Result<bool, String> {
    hook_present(path, ours, SWITCH_EVENT)
}

/// Whether our `Elicitation` entry is present too, so MCP forms reach the
/// phone. Missing on installs made before it existed; turning the feature on
/// again adds it.
pub fn claude_forms_hook_installed(path: &Path, ours: &str) -> Result<bool, String> {
    hook_present(path, ours, FORMS_EVENT)
}

fn hook_present(path: &Path, ours: &str, event: &str) -> Result<bool, String> {
    let f = read_claude_settings(path)?;
    let (_, n, _) = without_our_hook(&f.groups(event)?, ours);
    Ok(n > 0)
}

pub fn install_claude_hook(path: &Path, remove: bool, ours: &str) -> Result<String, String> {
    let mut f = read_claude_settings(path)?;
    let mut removed_any = 0;
    let mut all_exact = true;
    let mut kept_by_event = Vec::with_capacity(HOOK_EVENTS.len());
    for event in HOOK_EVENTS {
        let groups = match f.groups(event) {
            Ok(g) => g,
            // Turning off still removes our entries from the events we can
            // read; one we cannot read is left exactly as it is.
            Err(_) if remove => continue,
            Err(e) => return Err(e),
        };
        let (kept, removed, exact) = without_our_hook(&groups, ours);
        removed_any += removed;
        all_exact = all_exact && removed == 1 && exact;
        kept_by_event.push((*event, kept));
    }

    if remove {
        if removed_any == 0 {
            return Ok(format!(
                "the Vitruvian Remote Claude hooks are not in {}; nothing to remove",
                f.path.display()
            ));
        }
        for (event, kept) in kept_by_event {
            f.set_groups(event, kept);
        }
        f.write()?;
        return Ok(format!(
            "removed the Vitruvian Remote Claude hooks from {}{}",
            f.path.display(),
            f.backup_note()
        ));
    }

    if all_exact {
        return Ok(format!(
            "the Vitruvian Remote Claude hooks are already in {}; nothing to do",
            f.path.display()
        ));
    }

    for (event, mut kept) in kept_by_event {
        kept.push(our_group(ours, event));
        f.set_groups(event, kept);
    }
    f.write()?;

    let verb = if removed_any > 0 { "updated" } else { "added" };
    Ok(format!(
        "{verb} the Vitruvian Remote Claude hooks ({}) in {} ({ours}){}",
        HOOK_EVENTS.join(", "),
        f.path.display(),
        f.backup_note()
    ))
}

/// Adds any of our hook entries that are missing, when the feature is on with
/// exactly this helper's command in `PermissionRequest`. Installs made by an
/// older helper lack the later events; the helper calls this at start so an
/// update brings them in without turning the feature off and on. Another copy
/// of the helper (a test one with its own config dir) never rewrites the
/// installed entries to itself. `Ok(None)`: nothing to do.
pub fn repair_claude_hooks(path: &Path, ours: &str) -> Result<Option<String>, String> {
    if ours.is_empty() {
        return Ok(None);
    }
    let f = read_claude_settings(path)?;
    let (_, n, exact) = without_our_hook(&f.groups(SWITCH_EVENT)?, ours);
    if n != 1 || !exact {
        return Ok(None);
    }
    let mut missing = false;
    for event in HOOK_EVENTS {
        let (_, n, _) = without_our_hook(&f.groups(event)?, ours);
        missing = missing || n == 0;
    }
    if !missing {
        return Ok(None);
    }
    install_claude_hook(path, false, ours).map(Some)
}

fn our_group(ours: &str, event: &str) -> JsonValue {
    let timeout = if SETTLE_EVENTS.contains(&event) {
        SETTLE_TIMEOUT_SECONDS
    } else {
        HOOK_TIMEOUT_SECONDS
    };
    let mut hook_entry = JsonMap::new();
    hook_entry.insert("type".to_string(), JsonValue::String("command".to_string()));
    hook_entry.insert("command".to_string(), JsonValue::String(ours.to_string()));
    hook_entry.insert("timeout".to_string(), JsonValue::from_i64(timeout));
    let mut group_entry = JsonMap::new();
    group_entry.insert("matcher".to_string(), JsonValue::String(String::new()));
    group_entry.insert(
        "hooks".to_string(),
        JsonValue::Array(vec![JsonValue::Object(hook_entry)]),
    );
    JsonValue::Object(group_entry)
}

impl ClaudeSettingsFile {
    /// The hook groups for one event; an error when they are not an array.
    fn groups(&self, event: &str) -> Result<Vec<JsonValue>, String> {
        match self.hooks.get(event) {
            None => Ok(Vec::new()),
            Some(JsonValue::Array(arr)) => Ok(arr.clone()),
            Some(_) => Err(format!(
                r#"{}: "hooks.{event}" is not an array; left it untouched"#,
                self.path.display()
            )),
        }
    }

    fn set_groups(&mut self, event: &str, groups: Vec<JsonValue>) {
        if groups.is_empty() {
            self.hooks.remove(event);
        } else {
            self.hooks
                .insert(event.to_string(), JsonValue::Array(groups));
        }
        if self.hooks.is_empty() {
            self.settings.remove("hooks");
        } else {
            self.settings
                .insert("hooks".to_string(), JsonValue::Object(self.hooks.clone()));
        }
    }

    fn backup_note(&self) -> String {
        if !self.existed {
            String::new()
        } else {
            format!("; the previous file is at {}.bak", self.path.display())
        }
    }

    fn write(&self) -> Result<(), String> {
        let mut content = JsonValue::Object(self.settings.clone()).to_json_pretty();
        content.push('\n');

        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        if self.existed {
            let bak = PathBuf::from(format!("{}.bak", self.path.display()));
            std::fs::write(&bak, &self.orig).map_err(|e| format!("backup: {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&bak, std::fs::Permissions::from_mode(self.perm));
            }
        }
        let dir = self.path.parent().unwrap_or_else(|| Path::new("."));
        let base = self
            .path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("settings.json");
        let tmp = dir.join(format!(".{base}.tmp-{}", std::process::id()));
        std::fs::write(&tmp, content.as_bytes()).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(self.perm));
        }
        std::fs::rename(&tmp, &self.path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })?;
        Ok(())
    }
}

fn without_our_hook(groups: &[JsonValue], ours: &str) -> (Vec<JsonValue>, usize, bool) {
    let mut out = Vec::with_capacity(groups.len());
    let mut removed = 0;
    let mut exact = true;

    for g in groups {
        let gm = match g.as_object() {
            Some(m) => m,
            None => {
                out.push(g.clone());
                continue;
            }
        };
        let hs = match gm.get("hooks").and_then(|v| v.as_array()) {
            Some(a) => a,
            None => {
                out.push(g.clone());
                continue;
            }
        };
        let mut keep = Vec::with_capacity(hs.len());
        for h in hs {
            if let Some(hm) = h.as_object() {
                if let Some(c) = hm.get("command").and_then(|v| v.as_str()) {
                    if is_our_hook(c, ours) {
                        removed += 1;
                        exact = exact && c.trim() == ours;
                        continue;
                    }
                }
            }
            keep.push(h.clone());
        }
        if keep.len() == hs.len() {
            out.push(g.clone());
            continue;
        }
        if keep.is_empty() {
            continue;
        }
        let mut cp = gm.clone();
        cp.insert("hooks".to_string(), JsonValue::Array(keep));
        out.push(JsonValue::Object(cp));
    }

    (out, removed, exact)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http_util::{HttpResponse, TestServer};
    use crate::permission::tests::{
        assert_same_json, PermAgent, BASH_ASK, EXISTING_SETTINGS, TEST_HOOK_COMMAND,
    };
    use std::io::Cursor;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::Duration;

    static NEXT_HOOK_DIR: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir() -> PathBuf {
        let id = NEXT_HOOK_DIR.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("macagent-hook-test-{}-{}", std::process::id(), id));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_permission_hook_output() {
        let allow_out =
            "{\"hookSpecificOutput\":{\"hookEventName\":\"PermissionRequest\",\"decision\":{\"behavior\":\"allow\"}}}\n";
        let cases = [
            ("allow", 200u16, r#"{"decision":"allow"}"#, allow_out),
            (
                "deny with a message",
                200,
                r#"{"decision":"deny","message":"not on main & not <now>"}"#,
                "{\"hookSpecificOutput\":{\"hookEventName\":\"PermissionRequest\",\"decision\":{\"behavior\":\"deny\",\"message\":\"not on main & not <now>\"}}}\n",
            ),
            (
                "deny without one",
                200,
                r#"{"decision":"deny"}"#,
                "{\"hookSpecificOutput\":{\"hookEventName\":\"PermissionRequest\",\"decision\":{\"behavior\":\"deny\",\"message\":\"Denied from the phone\"}}}\n",
            ),
            ("ask", 200, r#"{"decision":"ask"}"#, ""),
            ("an unknown decision", 200, r#"{"decision":"maybe"}"#, ""),
            ("garbage", 200, r#"{"decision":"#, ""),
            ("a 401", 401, r#"{"error":"no"}"#, ""),
            ("a 500 that says allow", 500, r#"{"decision":"allow"}"#, ""),
        ];

        for (name, status, reply, want) in cases {
            let got_auth = Arc::new(Mutex::new(String::new()));
            let got_body = Arc::new(Mutex::new(String::new()));
            let ga = Arc::clone(&got_auth);
            let gb = Arc::clone(&got_body);
            let rep = reply.to_string();

            let srv = TestServer::start(move |req: &crate::http_util::HttpRequest| {
                assert_eq!(req.path, "/v1/claude/questions/ask");
                assert_eq!(req.method, "POST");
                *ga.lock().unwrap() = req.header("Authorization").to_string();
                *gb.lock().unwrap() = String::from_utf8_lossy(&req.body).to_string();
                HttpResponse::new(status, rep.as_bytes().to_vec())
                    .with_header("Content-Type", "application/json")
            });

            let out = permission_hook_output(Cursor::new(BASH_ASK), &srv.url(), "tok")
                .unwrap_or_default();
            assert_eq!(String::from_utf8_lossy(&out), want, "{name}");
            assert_eq!(*got_auth.lock().unwrap(), "Bearer tok", "{name}");
            assert_eq!(*got_body.lock().unwrap(), BASH_ASK, "{name}");
        }
    }

    #[test]
    fn test_permission_hook_falls_through_when_the_agent_is_down() {
        let out = permission_hook_output(Cursor::new(BASH_ASK), "http://127.0.0.1:1", "tok");
        assert!(out.is_none());

        let called = Arc::new(AtomicBool::new(false));
        let c2 = Arc::clone(&called);
        let srv = TestServer::start(move |_: &crate::http_util::HttpRequest| {
            c2.store(true, Ordering::SeqCst);
            HttpResponse::new(200, br#"{"decision":"allow"}"#.to_vec())
        });
        assert!(permission_hook_output(Cursor::new(BASH_ASK), &srv.url(), "").is_none());
        assert!(!called.load(Ordering::SeqCst));

        assert!(permission_hook_output(Cursor::new("not json"), &srv.url(), "tok").is_none());
        assert!(!called.load(Ordering::SeqCst));
    }

    #[test]
    fn test_run_permission_hook_without_a_token_prints_nothing() {
        let dir = temp_dir();
        let mut out = Vec::new();
        run_permission_hook(
            &[
                "--config-dir".to_string(),
                dir.to_string_lossy().to_string(),
                "--unknown-flag".to_string(),
            ],
            Cursor::new(BASH_ASK),
            &mut out,
        );
        assert!(out.is_empty());
    }

    #[test]
    fn test_permission_hook_against_the_real_agent() {
        let a = PermAgent::new(Duration::from_secs(5));
        let (tx, rx) = mpsc::sync_channel(1);
        let url = a.server.url().to_string();
        let tok = a.hook_tok.clone();
        std::thread::spawn(move || {
            let out = permission_hook_output(Cursor::new(BASH_ASK), &url, &tok);
            let _ = tx.send(out);
        });
        a.wait_pending(1);
        a.do_act(
            "POST",
            "/v1/claude/permissions/decide",
            r#"{"id":"p-1","decision":"allow"}"#,
        );
        let out = rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .expect("expected output");
        let s = String::from_utf8(out).unwrap();
        assert!(JsonValue::parse_bytes(s.as_bytes()).is_ok());
        assert!(s.contains(r#""behavior":"allow""#));
    }

    #[test]
    fn test_permission_hook_prints_the_helpers_output_as_is() {
        let out_json =
            r#"{"hookSpecificOutput":{"hookEventName":"Elicitation","action":"decline"}}"#;
        let reply = format!(r#"{{"output":{out_json}}}"#);
        let srv = TestServer::start(move |_req: &crate::http_util::HttpRequest| {
            HttpResponse::new(200, reply.as_bytes().to_vec())
                .with_header("Content-Type", "application/json")
        });
        let out = permission_hook_output(Cursor::new(BASH_ASK), &srv.url(), "tok").unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), format!("{out_json}\n"));

        // An output that is not an object prints nothing.
        let srv = TestServer::start(|_req: &crate::http_util::HttpRequest| {
            HttpResponse::new(200, br#"{"output":"allow"}"#.to_vec())
        });
        assert!(permission_hook_output(Cursor::new(BASH_ASK), &srv.url(), "tok").is_none());
    }

    #[test]
    fn test_permission_hook_falls_back_to_an_older_helper() {
        // A helper from before the questions endpoint answers 404 there.
        let paths = Arc::new(Mutex::new(Vec::new()));
        let p = Arc::clone(&paths);
        let srv = TestServer::start(move |req: &crate::http_util::HttpRequest| {
            p.lock().unwrap().push(req.path.clone());
            if req.path == "/v1/claude/permission/ask" {
                HttpResponse::new(200, br#"{"decision":"allow"}"#.to_vec())
            } else {
                HttpResponse::error(404, "not found")
            }
        });
        let out = permission_hook_output(Cursor::new(BASH_ASK), &srv.url(), "tok").unwrap();
        assert!(String::from_utf8(out)
            .unwrap()
            .contains(r#""behavior":"allow""#));
        assert_eq!(
            *paths.lock().unwrap(),
            vec!["/v1/claude/questions/ask", "/v1/claude/permission/ask"]
        );
    }

    #[test]
    fn test_hook_posts_to_the_port_the_agent_listens_on() {
        assert_eq!(hook_agent_url(), "http://127.0.0.1:7411");
        assert_eq!(
            hook_agent_url(),
            format!("http://{}", crate::server::default_listen())
        );
    }

    #[test]
    fn test_plan_approved_from_the_phone_end_to_end() {
        // Hook input -> helper -> phone answer -> the hook output Claude reads.
        let plan = r#"{"session_id":"s-1","cwd":"/Users/alice/src/acme","tool_name":"ExitPlanMode","tool_input":{"plan":"1. do it"},"permission_mode":"plan","hook_event_name":"PermissionRequest"}"#;
        let a = PermAgent::new(Duration::from_secs(5));
        a.a2ui.store(true, Ordering::SeqCst);
        let (tx, rx) = mpsc::sync_channel(1);
        let url = a.server.url().to_string();
        let tok = a.hook_tok.clone();
        std::thread::spawn(move || {
            let _ = tx.send(permission_hook_output(Cursor::new(plan), &url, &tok));
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while a.questions.is_empty() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let (status, _) = a.do_act(
            "POST",
            "/v1/claude/questions/answer",
            r#"{"id":"q-1","action":{"name":"approve","context":{"mode":"auto"}}}"#,
        );
        assert_eq!(status, 200);
        let out = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "{\"hookSpecificOutput\":{\"hookEventName\":\"PermissionRequest\",\"decision\":{\"behavior\":\"allow\",\"updatedInput\":{\"plan\":\"1. do it\"},\"updatedPermissions\":[{\"type\":\"setMode\",\"mode\":\"auto\",\"destination\":\"session\"}]}}}\n"
        );
    }

    #[test]
    fn test_install_adds_the_forms_hook_and_repairs_an_old_install() {
        let dir = temp_dir();
        let path = dir.join("settings.json");
        // An install from before the Elicitation entry existed.
        let old = format!(
            r#"{{"hooks":{{"PermissionRequest":[{{"matcher":"","hooks":[{{"type":"command","command":"{TEST_HOOK_COMMAND}","timeout":150}}]}}]}}}}"#
        );
        std::fs::write(&path, &old).unwrap();
        assert!(claude_hook_installed(&path, TEST_HOOK_COMMAND).unwrap());
        assert!(!claude_forms_hook_installed(&path, TEST_HOOK_COMMAND).unwrap());

        let msg = install_claude_hook(&path, false, TEST_HOOK_COMMAND).unwrap();
        assert!(msg.starts_with("updated"), "{msg}");
        assert!(claude_forms_hook_installed(&path, TEST_HOOK_COMMAND).unwrap());
        let parsed = JsonValue::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let hooks = parsed.get("hooks").unwrap();
        for event in HOOK_EVENTS {
            let groups = hooks.get_array(event).unwrap();
            assert_eq!(groups.len(), 1, "{event}");
            let h = &groups[0].get_array("hooks").unwrap()[0];
            assert_eq!(h.get_str("command"), TEST_HOOK_COMMAND);
            let want = if SETTLE_EVENTS.contains(event) {
                SETTLE_TIMEOUT_SECONDS
            } else {
                HOOK_TIMEOUT_SECONDS
            };
            assert_eq!(h.get_i64("timeout"), want, "{event}");
        }
        let msg = install_claude_hook(&path, false, TEST_HOOK_COMMAND).unwrap();
        assert!(msg.contains("already"), "{msg}");

        install_claude_hook(&path, true, TEST_HOOK_COMMAND).unwrap();
        assert!(!claude_forms_hook_installed(&path, TEST_HOOK_COMMAND).unwrap());
        assert_same_json(&path, "{}");
    }

    #[test]
    fn test_a_bad_elicitation_entry_does_not_hide_or_trap_the_switch() {
        let dir = temp_dir();
        let path = dir.join("settings.json");
        let start = format!(
            r#"{{"hooks":{{"Elicitation":"not an array","PermissionRequest":[{{"matcher":"","hooks":[{{"type":"command","command":"{TEST_HOOK_COMMAND}","timeout":150}}]}}]}}}}"#
        );
        std::fs::write(&path, &start).unwrap();
        // The switch still reads as on; forms reports the problem.
        assert!(claude_hook_installed(&path, TEST_HOOK_COMMAND).unwrap());
        assert!(claude_forms_hook_installed(&path, TEST_HOOK_COMMAND).is_err());
        // Turning off works and leaves the bad entry untouched.
        let msg = install_claude_hook(&path, true, TEST_HOOK_COMMAND).unwrap();
        assert!(msg.starts_with("removed"), "{msg}");
        assert!(!claude_hook_installed(&path, TEST_HOOK_COMMAND).unwrap());
        assert_same_json(&path, r#"{"hooks":{"Elicitation":"not an array"}}"#);
    }

    #[test]
    fn test_install_refuses_a_bad_elicitation_entry() {
        let dir = temp_dir();
        let path = dir.join("settings.json");
        let bad = r#"{"hooks":{"Elicitation":"not an array"}}"#;
        std::fs::write(&path, bad).unwrap();
        let err = install_claude_hook(&path, false, TEST_HOOK_COMMAND).unwrap_err();
        assert!(err.contains("hooks.Elicitation"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
    }

    #[test]
    fn test_agent_url_is_loopback_only() {
        assert!(is_loopback_url("http://127.0.0.1:7499"));
        assert!(is_loopback_url("http://localhost:7499"));
        assert!(is_loopback_url("http://[::1]:7499"));
        assert!(!is_loopback_url("http://100.64.0.1:7411"));
        assert!(!is_loopback_url("http://127.0.0.1.evil.test:80"));
        assert!(!is_loopback_url("https://example.com"));
    }

    #[test]
    fn test_install_claude_hook_add_idempotent_remove() {
        let dir = temp_dir();
        let path = dir.join("settings.json");
        std::fs::write(&path, EXISTING_SETTINGS).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }

        let msg = install_claude_hook(&path, false, TEST_HOOK_COMMAND).unwrap();
        assert!(msg.starts_with("added"), "{msg}");
        let added = std::fs::read_to_string(&path).unwrap();
        let parsed = JsonValue::parse_bytes(added.as_bytes()).unwrap();
        let pr = parsed
            .get("hooks")
            .unwrap()
            .get_array("PermissionRequest")
            .unwrap();
        assert_eq!(pr.len(), 1);
        assert_eq!(pr[0].get_str("matcher"), "");
        let hs = pr[0].get_array("hooks").unwrap();
        assert_eq!(hs.len(), 1);
        assert_eq!(hs[0].get_str("type"), "command");
        assert_eq!(hs[0].get_str("command"), TEST_HOOK_COMMAND);
        assert_eq!(hs[0].get_i64("timeout"), 150);

        for keep in [
            r#""speaker-broadcast done && echo <ok>""#,
            r#""~/bin/log-prompt""#,
            "12345678901234567890",
            r#""Bash(ls:*)""#,
            r#""model": "opus""#,
        ] {
            assert!(added.contains(keep), "lost {keep} in:\n{added}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perm = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(perm, 0o600);
        }
        let bak = std::fs::read_to_string(format!("{}.bak", path.display())).unwrap();
        assert_eq!(bak, EXISTING_SETTINGS);
        assert!(claude_hook_installed(&path, TEST_HOOK_COMMAND).unwrap());

        let msg = install_claude_hook(&path, false, TEST_HOOK_COMMAND).unwrap();
        assert!(msg.contains("already"));
        let again = std::fs::read_to_string(&path).unwrap();
        assert_eq!(again, added);

        let msg = install_claude_hook(&path, true, TEST_HOOK_COMMAND).unwrap();
        assert!(msg.starts_with("removed"));
        assert_same_json(&path, EXISTING_SETTINGS);
        assert!(!claude_hook_installed(&path, TEST_HOOK_COMMAND).unwrap());

        let msg = install_claude_hook(&path, true, TEST_HOOK_COMMAND).unwrap();
        assert!(msg.contains("nothing to remove"));
    }

    #[test]
    fn test_install_claude_hook_replaces_a_stale_entry_and_keeps_others() {
        let dir = temp_dir();
        let path = dir.join("settings.json");
        let stale = r#"{"hooks":{"PermissionRequest":[{"matcher":"","hooks":[{"type":"command","command":"~/.local/bin/vitruvian-remote-agent permission-hook","timeout":150},{"type":"command","command":"my-own-audit-hook"}]}]}}"#;
        std::fs::write(&path, stale).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        assert!(claude_hook_installed(&path, TEST_HOOK_COMMAND).unwrap());

        let msg = install_claude_hook(&path, false, TEST_HOOK_COMMAND).unwrap();
        assert!(msg.starts_with("updated"), "{msg}");
        let b = std::fs::read_to_string(&path).unwrap();
        // One entry per event.
        assert_eq!(b.matches("permission-hook").count(), HOOK_EVENTS.len());
        assert!(b.contains(TEST_HOOK_COMMAND));
        assert!(b.contains("my-own-audit-hook"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perm = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(perm, 0o644);
        }
        install_claude_hook(&path, true, TEST_HOOK_COMMAND).unwrap();
        assert_same_json(
            &path,
            r#"{"hooks":{"PermissionRequest":[{"matcher":"","hooks":[{"type":"command","command":"my-own-audit-hook"}]}]}}"#,
        );
    }

    #[test]
    fn test_install_claude_hook_creates_the_file() {
        let dir = temp_dir();
        let path = dir.join("nested").join("settings.json");
        install_claude_hook(&path, false, TEST_HOOK_COMMAND).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perm = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(perm, 0o600);
        }
        assert!(!Path::new(&format!("{}.bak", path.display())).exists());
        install_claude_hook(&path, true, TEST_HOOK_COMMAND).unwrap();
        assert_same_json(&path, "{}");
    }

    #[test]
    fn test_install_claude_hook_follows_a_symlink() {
        let dir = temp_dir();
        let target = dir.join("dotfiles-settings.json");
        let link = dir.join("settings.json");
        std::fs::write(&target, "{}").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, &link).unwrap();
            install_claude_hook(&link, false, TEST_HOOK_COMMAND).unwrap();
            let meta = std::fs::symlink_metadata(&link).unwrap();
            assert!(meta.file_type().is_symlink());
            let b = std::fs::read_to_string(&target).unwrap();
            assert!(b.contains(TEST_HOOK_COMMAND));
        }
    }

    #[test]
    fn test_shell_quote_and_is_our_hook() {
        assert_eq!(
            shell_quote("/Users/j/.local/bin/vitruvian-remote-agent"),
            "/Users/j/.local/bin/vitruvian-remote-agent"
        );
        assert_eq!(
            shell_quote("/Users/j/My Apps/it's"),
            r"'/Users/j/My Apps/it'\''s'"
        );
        let cases = [
            (TEST_HOOK_COMMAND, true),
            ("~/.local/bin/vitruvian-remote-agent permission-hook", true),
            ("'/Users/j/My Apps/vitruvian-remote-agent' permission-hook", true),
            (
                "'/Users/j/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.remote/bin/vitruvian-remote-agent' permission-hook --config-dir '/Users/j/Library/Application Support/com.vitruviansoftware.vitruvian/ToolData/dev.vitruvian.remote/config'",
                true,
            ),
            ("vitruvian-remote-agent token", false),
            ("other-tool permission-hook", false),
            ("speaker-broadcast done", false),
        ];
        for (c, want) in cases {
            assert_eq!(is_our_hook(c, TEST_HOOK_COMMAND), want, "{c}");
        }
    }

    #[test]
    fn test_hook_runs_the_bundled_agent_through_its_local_bin_link() {
        let dir = temp_dir();
        let bundled = dir
            .join("Vitruvian Remote Agent.app/Contents/MacOS")
            .join(HOOK_BINARY_NAME);
        std::fs::create_dir_all(bundled.parent().unwrap()).unwrap();
        std::fs::write(&bundled, b"agent").unwrap();
        let bundled = std::fs::canonicalize(&bundled).unwrap();
        let link = dir.join(".local/bin").join(HOOK_BINARY_NAME);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();

        // No link: the binary's own path.
        assert_eq!(hook_exe_path(&bundled, &link), bundled);

        // The installer's link to this very binary: the hook names the link,
        // so its text is the one a bare-binary install wrote before.
        std::os::unix::fs::symlink(&bundled, &link).unwrap();
        assert_eq!(hook_exe_path(&bundled, &link), link);

        // A link to some other copy (the Atrium tool's agent is running): its own path.
        let other = dir.join("other").join(HOOK_BINARY_NAME);
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        std::fs::write(&other, b"agent").unwrap();
        let other = std::fs::canonicalize(&other).unwrap();
        assert_eq!(hook_exe_path(&other, &link), other);

        // The old bare-binary install, where the link path is the binary itself.
        let bare = dir.join("bare").join(HOOK_BINARY_NAME);
        std::fs::create_dir_all(bare.parent().unwrap()).unwrap();
        std::fs::write(&bare, b"agent").unwrap();
        let bare = std::fs::canonicalize(&bare).unwrap();
        assert_eq!(hook_exe_path(&bare, &bare), bare);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_format_hook_command_and_extension_replacement() {
        let standalone_exe = "/Users/j/.local/bin/vitruvian-remote-agent";
        let ext_exe = "/Users/j/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.remote/bin/vitruvian-remote-agent";
        let ext_cfg = "/Users/j/Library/Application Support/com.vitruviansoftware.vitruvian/ToolData/dev.vitruvian.remote/config";

        assert_eq!(
            format_hook_command(standalone_exe, ""),
            format!("{standalone_exe} permission-hook")
        );
        assert_eq!(
            format_hook_command(standalone_exe, &default_config_dir().to_string_lossy()),
            format!("{standalone_exe} permission-hook")
        );
        let ext_cmd = format_hook_command(ext_exe, ext_cfg);
        let want_ext_cmd = format!("'{ext_exe}' permission-hook --config-dir '{ext_cfg}'");
        assert_eq!(ext_cmd, want_ext_cmd);

        let dir = temp_dir();
        let path = dir.join("settings.json");
        install_claude_hook(&path, false, &format!("{standalone_exe} permission-hook")).unwrap();
        let msg = install_claude_hook(&path, false, &ext_cmd).unwrap();
        assert!(msg.starts_with("updated"));
        let b = std::fs::read_to_string(&path).unwrap();
        assert_eq!(b.matches("permission-hook").count(), HOOK_EVENTS.len());
        assert!(b.contains(&ext_cmd));

        let msg = install_claude_hook(&path, false, &format!("{standalone_exe} permission-hook"))
            .unwrap();
        assert!(msg.starts_with("updated"));
        let b2 = std::fs::read_to_string(&path).unwrap();
        assert_eq!(b2.matches("permission-hook").count(), HOOK_EVENTS.len());
        assert!(!b2.contains("--config-dir"));
    }

    /// BASH_ASK as Claude Code reports it once the command ran.
    fn finished_bash(event: &str, response_bytes: usize) -> String {
        let ask = JsonValue::parse(BASH_ASK).unwrap();
        let mut m = JsonMap::new();
        m.insert(
            "session_id".to_string(),
            ask.get("session_id").unwrap().clone(),
        );
        m.insert(
            "hook_event_name".to_string(),
            JsonValue::String(event.to_string()),
        );
        m.insert(
            "tool_name".to_string(),
            JsonValue::String("Bash".to_string()),
        );
        m.insert(
            "tool_input".to_string(),
            ask.get("tool_input").unwrap().clone(),
        );
        m.insert(
            "tool_use_id".to_string(),
            JsonValue::String("toolu_1".to_string()),
        );
        m.insert(
            "tool_response".to_string(),
            JsonValue::String("x".repeat(response_bytes)),
        );
        JsonValue::Object(m).to_json_string()
    }

    #[test]
    fn test_a_finished_call_is_reported_and_prints_nothing() {
        for event in SETTLE_EVENTS {
            // A response bigger than a request body may be: still reported,
            // without the response.
            let input = finished_bash(event, MAX_REQUEST_BODY + 10);
            let got = Arc::new(Mutex::new((String::new(), String::new(), String::new())));
            let g = Arc::clone(&got);
            let srv = TestServer::start(move |req: &crate::http_util::HttpRequest| {
                *g.lock().unwrap() = (
                    req.path.clone(),
                    req.header("Authorization").to_string(),
                    String::from_utf8_lossy(&req.body).to_string(),
                );
                HttpResponse::new(200, br#"{"dropped":1}"#.to_vec())
            });
            let out = permission_hook_output(Cursor::new(input), &srv.url(), "tok");
            assert!(out.is_none(), "{event}");
            let (path, auth, body) = got.lock().unwrap().clone();
            assert_eq!(path, "/v1/claude/questions/settled", "{event}");
            assert_eq!(auth, "Bearer tok");
            let b = JsonValue::parse(&body).unwrap();
            assert_eq!(b.get_str("hook_event_name"), *event);
            assert_eq!(b.get_str("session_id"), "s-1");
            assert_eq!(b.get_str("tool_name"), "Bash");
            assert_eq!(
                b.get("tool_input").unwrap(),
                JsonValue::parse(BASH_ASK)
                    .unwrap()
                    .get("tool_input")
                    .unwrap()
            );
            assert!(b.get("tool_response").is_none());
        }
        // An older helper (404) or none at all: still nothing printed, quickly.
        let srv = TestServer::start(|_: &crate::http_util::HttpRequest| {
            HttpResponse::new(404, b"not found".to_vec())
        });
        assert!(permission_hook_output(
            Cursor::new(finished_bash("PostToolUse", 10)),
            &srv.url(),
            "tok"
        )
        .is_none());
        let start = std::time::Instant::now();
        assert!(permission_hook_output(
            Cursor::new(finished_bash("PostToolUse", 10)),
            "http://127.0.0.1:1",
            "tok"
        )
        .is_none());
        assert!(start.elapsed() < HOOK_SETTLE_TIMEOUT + Duration::from_secs(1));
    }

    #[test]
    fn test_a_prompt_approved_on_the_mac_releases_its_hook() {
        let a = PermAgent::new(Duration::from_secs(30));
        let (tx, rx) = mpsc::sync_channel(1);
        let url = a.server.url().to_string();
        let tok = a.hook_tok.clone();
        std::thread::spawn(move || {
            let _ = tx.send(permission_hook_output(Cursor::new(BASH_ASK), &url, &tok));
        });
        a.wait_pending(1);
        // The command ran (approved on the Mac): the PostToolUse hook reports it.
        let out = permission_hook_output(
            Cursor::new(finished_bash("PostToolUse", 100)),
            a.server.url(),
            &a.hook_tok,
        );
        assert!(out.is_none());
        // The waiting hook prints nothing (Claude has moved on) and exits.
        let waiting = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(waiting.is_none());
        assert_eq!(a.perms.len(), 0);
    }

    #[test]
    fn test_repair_adds_missing_entries_only_for_this_helper() {
        let dir = temp_dir();
        let path = dir.join("settings.json");
        let entry = |cmd: &str| {
            format!(
                r#"{{"hooks":{{"PermissionRequest":[{{"matcher":"","hooks":[{{"type":"command","command":"{cmd}","timeout":150}}]}}]}}}}"#
            )
        };

        // Feature off (no file, or no entry): nothing is written.
        assert_eq!(repair_claude_hooks(&path, TEST_HOOK_COMMAND).unwrap(), None);
        assert!(!path.exists());
        std::fs::write(&path, EXISTING_SETTINGS).unwrap();
        assert_eq!(repair_claude_hooks(&path, TEST_HOOK_COMMAND).unwrap(), None);
        assert_same_json(&path, EXISTING_SETTINGS);

        // Another copy of the helper (other config dir) installed it: left alone.
        let other = format!("{TEST_HOOK_COMMAND} --config-dir /tmp/other");
        let theirs = entry(&other);
        std::fs::write(&path, &theirs).unwrap();
        assert!(claude_hook_installed(&path, TEST_HOOK_COMMAND).unwrap());
        assert_eq!(repair_claude_hooks(&path, TEST_HOOK_COMMAND).unwrap(), None);
        assert_same_json(&path, &theirs);

        // Our own install from an older helper: the rest are added.
        std::fs::write(&path, entry(TEST_HOOK_COMMAND)).unwrap();
        let msg = repair_claude_hooks(&path, TEST_HOOK_COMMAND)
            .unwrap()
            .unwrap();
        assert!(msg.starts_with("updated"), "{msg}");
        let parsed = JsonValue::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for event in HOOK_EVENTS {
            let groups = parsed.get("hooks").unwrap().get_array(event).unwrap();
            assert_eq!(groups.len(), 1, "{event}");
        }
        // Named literally: the loop above would pass with the list cut short.
        for event in [
            "PermissionRequest",
            "Elicitation",
            "PostToolUse",
            "PostToolUseFailure",
        ] {
            let h = &parsed.get("hooks").unwrap().get_array(event).unwrap()[0]
                .get_array("hooks")
                .unwrap()[0];
            assert_eq!(h.get_str("command"), TEST_HOOK_COMMAND, "{event}");
        }
        // Complete: nothing more to do.
        assert_eq!(repair_claude_hooks(&path, TEST_HOOK_COMMAND).unwrap(), None);
    }
}
