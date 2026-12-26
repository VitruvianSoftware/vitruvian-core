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

//! `chatgpt:<model>` (`codex:` too): plans with the person's ChatGPT plan
//! through their own Codex CLI, with no API key. A port of Freefall's
//! `providers/chatgpt.py`:
//!
//! - `codex` is found in the usual install folders, then absolute PATH
//!   folders, or named by `FREEFALL_CODEX_BIN`; the file and its folders
//!   must be owned by root or the person and not writable by others. Pilot
//!   never installs it and never reads its sign-in: it only runs it.
//! - It runs as `codex app-server` (JSON-RPC over stdio) with the shell,
//!   apps, plugins, browser, computer use, image tools, sub-agents, web
//!   search and every MCP server off (the running server must then report
//!   no MCP server on), a read-only sandbox, approvals never granted and
//!   ephemeral threads. The model gets one tool, `freefall_commands`,
//!   which hands Pilot its command lines; they go through the same parser
//!   and safety gate as any model's text. Any other step stops the turn.
//! - It must be signed in with ChatGPT. An API-key sign-in is refused, so a
//!   plan meant to be free never bills a key.
//!
//! Pilot's own on top of Freefall's:
//!
//! - Codex runs under the same macOS sandbox as the other harnesses
//!   ([`super::harness::Sandbox`]): no program but its own, no files of the
//!   person's but its own folder, no credential file.
//! - Its environment is trimmed (no API keys), as Freefall trims it.
//! - When `~/.codex` is not signed in with ChatGPT (it may hold an API key
//!   the person uses elsewhere), Pilot keeps its own Codex folder
//!   (`~/.freefall/codex-home`), signed in with `pilot-brain chatgpt login`,
//!   so the person's own Codex sign-in is never replaced.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{Value, json};

use super::harness::Link;
use crate::planner::ModelCall;

pub const TOOL_NAME: &str = "freefall_commands";
pub const MAX_LINES_PER_CALL: usize = 24;
pub const MAX_LINE_CHARS: usize = 2000;

pub const TOOL_PREAMBLE: &str = "You are running inside Vitruvian Pilot through the Codex CLI. You have exactly one tool, \
freefall_commands. Deliver this turn's command lines by calling freefall_commands once with all of them, \
then end your turn. Do not write the commands as chat text and do not use any other tool.\n\n";

/// Codex features turned off, when this Codex has them (an unknown
/// `--disable` name makes it refuse to start). Freefall's list, and the two
/// tools that run code it has gained since (`js_repl`, `code_mode`).
pub const DISABLE_FEATURES: &[&str] = &[
    "shell_tool",
    "unified_exec",
    "apps",
    "plugins",
    "browser_use",
    "browser_use_external",
    "computer_use",
    "in_app_browser",
    "image_generation",
    "view_image",
    "multi_agent",
    "multi_agent_v2",
    "memories",
    "hooks",
    "goals",
    "sleep_tool",
    "tool_suggest",
    "web_search_request",
    "web_search_cached",
    "standalone_web_search",
    "skill_mcp_dependency_install",
    "request_permissions_tool",
    "js_repl",
    "code_mode",
];
/// A Codex that cannot turn these off is not run (fail closed).
pub const REQUIRED_DISABLED: &[&str] = &["shell_tool"];
/// The steps a turn may contain; any other means Codex used a tool it
/// should not have, and the turn stops.
pub const ALLOWED_ITEMS: &[&str] = &[
    "userMessage",
    "agentMessage",
    "reasoning",
    "plan",
    "dynamicToolCall",
    "contextCompaction",
];

pub const SIGN_IN_HINT: &str = "Pick ChatGPT plan in Pilot's panel and press Sign in with ChatGPT.";
pub const INSTALL_HINT: &str = "Pilot could not find a trusted Codex CLI. Install it (see \
developers.openai.com/codex), or set FREEFALL_CODEX_BIN to its absolute path.";

/// How long one turn may take.
pub const TURN_TIMEOUT: Duration = Duration::from_secs(90);
const START_TIMEOUT: Duration = Duration::from_secs(30);

/// The one tool the model gets.
pub fn tool_spec() -> Value {
    json!({
        "type": "function",
        "name": TOOL_NAME,
        "description": "Hand Vitruvian Pilot the next command lines to run on the user's Mac. Each string is one \
    command in the grammar from your instructions (for example: press cmd+t, click 412 230, type \"hello\", \
    done \"summary\"). Pilot checks every line with its safety gate before anything happens.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "lines": {
                    "type": "array",
                    "items": {"type": "string"},
                    "minItems": 1,
                    "maxItems": MAX_LINES_PER_CALL,
                    "description": "Command lines, in order, one command per string."
                }
            },
            "required": ["lines"],
            "additionalProperties": false
        }
    })
}

// ── Finding the CLI ───────────────────────────────────────────────────────

/// Owned by root or `me`, not writable by others, and group-writable only
/// for wheel or admin (Homebrew's /opt/homebrew/bin is admin-writable).
pub fn safe_owner(uid: u32, gid: u32, mode: u32, me: u32) -> bool {
    if !(uid == 0 || uid == me) || mode & 0o002 != 0 {
        return false;
    }
    mode & 0o020 == 0 || gid == 0 || gid == 80
}

fn safe_item(p: &Path, me: u32) -> bool {
    std::fs::metadata(p).is_ok_and(|m| safe_owner(m.uid(), m.gid(), m.mode(), me))
}

/// `path` itself when it is an absolute executable file that only root,
/// admins or `me` can replace: the file, its folder, and the file and
/// folder a link points to.
pub fn trusted_executable(path: &Path, me: u32) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let real = path.canonicalize().ok()?;
    let meta = std::fs::metadata(&real).ok()?;
    if !meta.is_file() || meta.mode() & 0o111 == 0 {
        return None;
    }
    let folders = [path.parent()?, real.as_path(), real.parent()?];
    folders
        .iter()
        .all(|p| safe_item(p, me))
        .then(|| path.to_path_buf())
}

/// The Codex app bundled with the ChatGPT desktop app (public #2124).
pub const CHATGPT_APP_CODEX: &str = "Applications/ChatGPT.app/Contents/Resources/codex-cli/bin";
/// Total seconds `find_codex` may spend running `codex --version` across candidates.
pub const PROBE_BUDGET: Duration = Duration::from_secs(5);
const FAILED_PROBE_TTL: Duration = Duration::from_secs(60);

type ProbeKey = (PathBuf, i64, i64, u64);
static PROBES: LazyLock<Mutex<HashMap<ProbeKey, (bool, Instant)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Clear cached `codex --version` probe results (tests).
pub fn clear_probe_cache() {
    PROBES.lock().unwrap().clear();
}

/// Whether `codex --version` exits 0, cached by canonical path, mtime, and size.
/// A working install is probed once per process; a failing one is retried after 60 s.
pub fn answers_version(codex: &Path, timeout: Duration) -> bool {
    answers_version_with(codex, timeout, |exe, left| {
        use std::process::{Command, Stdio};
        let mut child = match Command::new(exe)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => return false,
        };
        let deadline = Instant::now() + left;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return status.success(),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
            }
        }
    })
}

/// Same as [`answers_version`] with a caller-supplied probe runner.
pub fn answers_version_with(
    codex: &Path,
    timeout: Duration,
    mut run: impl FnMut(&Path, Duration) -> bool,
) -> bool {
    let Ok(meta) = std::fs::metadata(codex) else {
        return false;
    };
    let real = codex.canonicalize().unwrap_or_else(|_| codex.to_path_buf());
    let key = (real, meta.mtime(), meta.mtime_nsec(), meta.size());
    let now = Instant::now();
    if let Some(&(ok, at)) = PROBES.lock().unwrap().get(&key)
        && (ok || now.duration_since(at) < FAILED_PROBE_TTL)
    {
        return ok;
    }
    let ok = run(codex, timeout);
    PROBES.lock().unwrap().insert(key, (ok, now));
    ok
}

/// Where `codex` usually lives, searched before PATH so an earlier PATH
/// folder cannot shadow a normal install.
pub fn candidate_dirs(home: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = [".local/bin"]
        .iter()
        .map(|r| home.join(r))
        .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from))
        .chain(
            [".npm-global/bin", ".bun/bin", ".volta/bin", ".cargo/bin"]
                .iter()
                .map(|r| home.join(r)),
        )
        .collect();
    let mut nvm: Vec<PathBuf> = std::fs::read_dir(home.join(".nvm/versions/node"))
        .map(|d| d.flatten().map(|e| e.path().join("bin")).collect())
        .unwrap_or_default();
    nvm.sort();
    nvm.reverse();
    dirs.extend(nvm);
    // Last: a broken npm Codex earlier is skipped when multiple installs exist.
    dirs.push(PathBuf::from("/").join(CHATGPT_APP_CODEX));
    dirs.push(home.join(CHATGPT_APP_CODEX));
    dirs
}

/// PATH folders that may be searched: absolute only, never empty, relative
/// or the current folder.
pub fn path_dirs(path: &str, cwd: Option<&Path>) -> Vec<PathBuf> {
    let here = cwd.and_then(|c| c.canonicalize().ok());
    path.split(':')
        .filter(|e| e.starts_with('/'))
        .map(PathBuf::from)
        .filter(|e| here.is_none() || e.canonicalize().ok() != here)
        .collect()
}

/// The person's Codex CLI, or None. `FREEFALL_CODEX_BIN` must be an
/// absolute trusted executable, and nothing else is tried.
pub fn find_codex(env: &super::Env, home: &Path, me: u32) -> Option<PathBuf> {
    find_codex_with(env, home, me, answers_version)
}

/// Same as [`find_codex`] with a caller-supplied version probe. When multiple
/// distinct installs are found, the first passing `works` wins; a single
/// install or explicit `FREEFALL_CODEX_BIN` is never probed.
pub fn find_codex_with(
    env: &super::Env,
    home: &Path,
    me: u32,
    works: impl FnMut(&Path, Duration) -> bool,
) -> Option<PathBuf> {
    if let Some(explicit) = env.get("FREEFALL_CODEX_BIN") {
        let p = PathBuf::from(explicit.trim());
        return trusted_executable(&p, me);
    }
    let cwd = std::env::current_dir().ok();
    let folders: Vec<PathBuf> = candidate_dirs(home)
        .into_iter()
        .chain(path_dirs(env.get("PATH").unwrap_or(""), cwd.as_deref()))
        .collect();
    find_codex_in(&folders, me, works)
}

fn find_codex_in(
    folders: &[PathBuf],
    me: u32,
    mut works: impl FnMut(&Path, Duration) -> bool,
) -> Option<PathBuf> {
    let mut seen = BTreeSet::new();
    let mut real_seen = BTreeSet::new();
    let mut found = Vec::new();
    for folder in folders {
        if !seen.insert(folder.clone()) || !safe_item(folder, me) {
            continue;
        }
        if let Some(exe) = trusted_executable(&folder.join("codex"), me) {
            let same = exe.canonicalize().unwrap_or_else(|_| exe.clone());
            if real_seen.insert(same) {
                found.push(exe);
            }
        }
    }
    if found.len() <= 1 {
        return found.into_iter().next();
    }
    let end = Instant::now() + PROBE_BUDGET;
    for exe in &found {
        let Some(left) = end.checked_duration_since(Instant::now()) else {
            break;
        };
        if left.is_zero() {
            break;
        }
        if works(exe, left) {
            return Some(exe.clone());
        }
    }
    found.into_iter().next()
}

/// The program that really runs: npm's `codex` is a Node launcher
/// (`bin/codex.js`) for a native binary in its package, which Pilot runs
/// directly so that its sandbox allows one program and no Node.
pub fn native(program: &Path, me: u32) -> Option<PathBuf> {
    let real = program.canonicalize().ok()?;
    if real.extension().is_none_or(|e| e != "js") {
        return Some(real);
    }
    let package = real.parent()?.parent()?;
    let (arch, triple) = if cfg!(target_arch = "x86_64") {
        ("x64", "x86_64-apple-darwin")
    } else {
        ("arm64", "aarch64-apple-darwin")
    };
    let vendor = package
        .join("node_modules/@openai")
        .join(format!("codex-darwin-{arch}"))
        .join("vendor")
        .join(triple);
    [
        vendor.join("bin/codex"),
        vendor.join("codex/codex"),
        package.join("vendor").join(triple).join("codex/codex"),
    ]
    .iter()
    .find_map(|p| trusted_executable(p, me))
    .and_then(|p| p.canonicalize().ok())
}

// ── Sign-in ───────────────────────────────────────────────────────────────

/// What a Codex folder is signed in with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignIn {
    ChatGpt,
    ApiKey,
    SignedOut,
    Unknown,
}

impl SignIn {
    pub fn word(self) -> &'static str {
        match self {
            SignIn::ChatGpt => "chatgpt",
            SignIn::ApiKey => "api-key",
            SignIn::SignedOut => "signed-out",
            SignIn::Unknown => "unknown",
        }
    }
}

/// `codex login status` read as a category; its words (with an API key,
/// a masked key) are never kept or shown.
pub fn login_kind(code: Option<i32>, output: &str) -> SignIn {
    let text = output.to_lowercase();
    if code != Some(0) || text.contains("not logged in") {
        SignIn::SignedOut
    } else if text.contains("chatgpt") {
        SignIn::ChatGpt
    } else if text.contains("api key") {
        SignIn::ApiKey
    } else {
        SignIn::Unknown
    }
}

/// Pilot's own Codex folder: `<data dir>/codex-home` (`~/.freefall`).
pub fn own_home(home: &Path, env: &super::Env) -> PathBuf {
    let data = env
        .get("FREEFALL_DATA_DIR")
        .map(|d| match d.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(d),
        })
        .unwrap_or_else(|| home.join(".freefall"));
    data.join("codex-home")
}

/// The Codex folder to plan with: `FREEFALL_CODEX_HOME` when set, else the
/// person's own (`$CODEX_HOME` or `~/.codex`) when it is signed in with
/// ChatGPT, else Pilot's own. `status` reads a folder's sign-in.
pub fn choose_home(
    home: &Path,
    env: &super::Env,
    status: &mut dyn FnMut(&Path) -> SignIn,
) -> (PathBuf, SignIn) {
    if let Some(h) = env.get("FREEFALL_CODEX_HOME") {
        let h = PathBuf::from(h);
        let s = status(&h);
        return (h, s);
    }
    let theirs = env
        .get("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".codex"));
    if theirs.is_dir() && status(&theirs) == SignIn::ChatGpt {
        return (theirs, SignIn::ChatGpt);
    }
    let own = own_home(home, env);
    let s = if own.is_dir() {
        status(&own)
    } else {
        SignIn::SignedOut
    };
    (own, s)
}

// ── Locking it down ───────────────────────────────────────────────────────

/// `codex features list`: the first word of each line.
pub fn features(output: &str) -> BTreeSet<String> {
    output
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .map(str::to_string)
        .collect()
}

/// The `--disable` flags this Codex takes, or why it will not be run.
pub fn disable_flags(available: &BTreeSet<String>) -> Result<Vec<String>, String> {
    let missing: Vec<&str> = REQUIRED_DISABLED
        .iter()
        .copied()
        .filter(|f| !available.contains(*f))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "this Codex CLI cannot turn off {}, so Pilot will not run it. Update Codex and try again.",
            missing.join(", ")
        ));
    }
    Ok(DISABLE_FEATURES
        .iter()
        .filter(|f| available.contains(**f))
        .flat_map(|f| ["--disable".to_string(), f.to_string()])
        .collect())
}

/// The names in `codex mcp list --json`, or None when one cannot be named
/// (a server Pilot cannot name is one it cannot turn off).
pub fn mcp_names(output: &str) -> Option<Vec<String>> {
    let list: Vec<Value> = serde_json::from_str(output).ok()?;
    list.iter()
        .map(|s| {
            s["name"]
                .as_str()
                .filter(|n| !n.is_empty())
                .map(str::to_string)
        })
        .collect()
}

fn bare_key(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `codex app-server` with `flags` and every MCP server in `names` off.
pub fn app_server_args(flags: &[String], names: &[String]) -> Result<Vec<String>, String> {
    let mut args = vec!["app-server".to_string()];
    args.extend(flags.iter().cloned());
    args.extend(["-c".into(), r#"web_search="disabled""#.into()]);
    for name in names {
        if !bare_key(name) {
            return Err(format!(
                "cannot turn off the Codex MCP server {name:?} for Pilot; rename or disable it in Codex's config.toml"
            ));
        }
        args.extend(["-c".into(), format!("mcp_servers.{name}.enabled=false")]);
    }
    Ok(args)
}

/// The MCP servers `args` turned off.
pub fn disabled_servers(args: &[String]) -> BTreeSet<String> {
    args.iter()
        .filter_map(|a| {
            a.strip_prefix("mcp_servers.")
                .and_then(|r| r.strip_suffix(".enabled=false"))
                .map(str::to_string)
        })
        .collect()
}

// ── A turn's input and output ─────────────────────────────────────────────

/// The tool's arguments as clean command lines: strings only, no blank
/// lines, capped.
pub fn split_lines(raw: &Value) -> Vec<String> {
    let items = if raw.is_object() { &raw["lines"] } else { raw };
    let items: Vec<Value> = match items {
        Value::String(s) => vec![Value::String(s.clone())],
        Value::Array(a) => a.clone(),
        _ => return vec![],
    };
    let mut out = Vec::new();
    for item in items.iter().take(MAX_LINES_PER_CALL) {
        let Some(s) = item.as_str() else { continue };
        for line in s.replace('\r', "\n").split('\n') {
            let line = line.trim();
            if !line.is_empty() {
                out.push(line.chars().take(MAX_LINE_CHARS).collect());
            }
        }
    }
    out.truncate(MAX_LINES_PER_CALL);
    out
}

/// (instructions, the turn's input): the system text after the tool
/// preamble; the pictures inline as data URLs, then the turn's text.
pub fn build_input(call: &ModelCall) -> (String, Vec<Value>) {
    let system = call
        .messages
        .iter()
        .filter(|m| m.role == "system" && !m.content.is_empty())
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let convo: Vec<_> = call
        .messages
        .iter()
        .filter(|m| m.role != "system" && !m.content.is_empty())
        .collect();
    let text = if convo.len() == 1 {
        convo[0].content.clone()
    } else {
        convo
            .iter()
            .map(|m| format!("[{}]\n{}", m.role, m.content))
            .collect::<Vec<_>>()
            .join("\n\n")
    };
    let text = if text.is_empty() {
        "Look at the screen and choose the next commands.".to_string()
    } else {
        text
    };
    let mut items: Vec<Value> = call
        .images
        .iter()
        .map(|f| {
            json!({"type": "image", "url": format!(
                "data:image/jpeg;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(&f.jpeg)
            )})
        })
        .collect();
    items.push(json!({"type": "text", "text": text, "text_elements": []}));
    (format!("{TOOL_PREAMBLE}{system}"), items)
}

/// Codex's error in plain words: often the API's JSON body is its message,
/// and the readable part is the inner message. A model the plan does not
/// offer gets a next step: `model` is the one Pilot asked for, "" when it
/// asked for none.
pub fn codex_error(prefix: &str, err: &Value, model: Option<&str>) -> String {
    let raw = err["message"].as_str().unwrap_or("unknown").to_string();
    let mut text = raw.clone();
    let mut code = String::new();
    if let Some(start) = raw.find('{') {
        let mut de = serde_json::Deserializer::from_str(&raw[start..]).into_iter::<Value>();
        if let Some(Ok(body)) = de.next() {
            let inner = if body["error"].is_object() {
                &body["error"]
            } else {
                &body
            };
            if let Some(msg) = inner["message"]
                .as_str()
                .map(str::trim)
                .filter(|m| !m.is_empty())
            {
                let head = raw[..start].trim_matches(|c| c == ' ' || c == ':');
                text = if head.is_empty() {
                    msg.to_string()
                } else {
                    format!("{head}: {msg}")
                };
                code = inner["code"].as_str().unwrap_or("").to_string();
            }
        }
    }
    let mut out = format!("{prefix}: {}", text.chars().take(300).collect::<String>());
    let lower = raw.to_lowercase();
    let not_on_plan = code == "model_not_found"
        || lower.contains("model_not_found")
        || lower.contains("model is not supported")
        || (lower.contains("model") && lower.contains("does not exist"));
    if not_on_plan {
        match model {
            Some(m) if !m.is_empty() => out.push_str(&format!(
                " Pilot asked Codex for \"{}\". Pick the model \"default\" so Codex picks one your ChatGPT plan includes.",
                m.chars().take(80).collect::<String>()
            )),
            Some(_) => out.push_str(
                " Pilot asked for no model, so Codex used the \"model\" line in its config.toml. Remove it or set a model your ChatGPT plan includes.",
            ),
            None => out.push_str(" Pick the model \"default\"."),
        }
    }
    out
}

// ── The app-server connection ─────────────────────────────────────────────

/// A connection to `codex app-server`: the link, the next request id, the
/// servers it was told to turn off, and the messages that arrived while it
/// waited for an answer (a turn's first steps can come before turn/start's
/// answer).
pub struct Codex<L: Link> {
    link: L,
    next_id: u64,
    early: VecDeque<Value>,
}

/// Codex's requests Pilot answers with a refusal of the action itself.
const V2_APPROVALS: &[&str] = &[
    "item/commandExecution/requestApproval",
    "item/fileChange/requestApproval",
    "item/permissions/requestApproval",
];
const V1_APPROVALS: &[&str] = &["execCommandApproval", "applyPatchApproval"];

impl<L: Link> Codex<L> {
    /// `initialize`, `account/read` (it must be signed in with ChatGPT) and
    /// `mcpServerStatus/list` (every server one Pilot turned off, with no
    /// tools), or the reason it will not be used.
    pub fn start(link: L, disabled: &BTreeSet<String>) -> Result<Codex<L>, String> {
        let mut c = Codex {
            link,
            next_id: 0,
            early: VecDeque::new(),
        };
        c.request(
            "initialize",
            json!({
                "clientInfo": {"name": "vitruvian-pilot", "title": "Vitruvian Pilot", "version": crate::session::BRAIN},
                "capabilities": {"experimentalApi": true}
            }),
            START_TIMEOUT,
        )?;
        c.link.send(&json!({"method": "initialized"}))?;
        let account = c.request("account/read", json!({}), START_TIMEOUT)?;
        match account["account"]["type"].as_str() {
            Some("chatgpt") => {}
            Some("apiKey") => {
                return Err(format!(
                    "Codex is signed in with an API key, not a ChatGPT plan, so Pilot will not use it (it would bill the key). {SIGN_IN_HINT}"
                ));
            }
            Some(other) => {
                return Err(format!(
                    "Codex is signed in with {other}, not a ChatGPT plan. {SIGN_IN_HINT}"
                ));
            }
            None => return Err(format!("Codex is not signed in. {SIGN_IN_HINT}")),
        }
        c.verify_no_mcp(disabled)?;
        c.early.clear();
        Ok(c)
    }

    fn verify_no_mcp(&mut self, disabled: &BTreeSet<String>) -> Result<(), String> {
        let mut cursor: Option<String> = None;
        for _ in 0..50 {
            let mut params = json!({"detail": "toolsAndAuthOnly"});
            if let Some(c) = &cursor {
                params["cursor"] = json!(c);
            }
            let page = self
                .request("mcpServerStatus/list", params, START_TIMEOUT)
                .map_err(|e| {
                    format!("could not confirm that Codex MCP servers are off ({e}), so Pilot will not use this Codex")
                })?;
            let Some(data) = page["data"].as_array() else {
                return Err(
                    "could not confirm that Codex MCP servers are off (unexpected answer)".into(),
                );
            };
            for server in data {
                let name = server["name"].as_str().unwrap_or("");
                let has_tools = match &server["tools"] {
                    Value::Null => false,
                    Value::Array(a) => !a.is_empty(),
                    Value::Object(o) => !o.is_empty(),
                    _ => true,
                };
                if !disabled.contains(name) || has_tools {
                    return Err(format!(
                        "the Codex MCP server {name:?} is still on, so Pilot will not use this Codex. Disable it in Codex's config.toml"
                    ));
                }
            }
            cursor = page["nextCursor"].as_str().map(str::to_string);
            if cursor.is_none() {
                return Ok(());
            }
        }
        Err("could not confirm that Codex MCP servers are off (too many pages)".into())
    }

    /// One request and its answer. Messages that come first are kept for
    /// the turn.
    pub fn request(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.link
            .send(&json!({"method": method, "id": id, "params": params}))?;
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("the Codex CLI did not answer {method} in time"));
            }
            let msg = self.link.next(left)?;
            if msg.get("method").is_some() {
                self.early.push_back(msg);
                continue;
            }
            if msg["id"] == json!(id) {
                if msg.get("error").is_some() {
                    return Err(codex_error(
                        &format!("Codex {method} failed"),
                        &msg["error"],
                        None,
                    ));
                }
                return Ok(msg["result"].clone());
            }
        }
    }

    fn reply(&mut self, request: &Value, body: Value) -> Result<(), String> {
        let mut msg = json!({"id": request["id"]});
        if let Some(e) = body.get("error") {
            msg["error"] = e.clone();
        } else {
            msg["result"] = body;
        }
        self.link.send(&msg)
    }

    fn deny(&mut self, request: &Value) -> Result<(), String> {
        let method = request["method"].as_str().unwrap_or("");
        let body = if V2_APPROVALS.contains(&method) {
            json!({"decision": "cancel"})
        } else if V1_APPROVALS.contains(&method) {
            json!({"decision": "abort"})
        } else {
            json!({"error": {"code": -32601, "message": "not supported by Vitruvian Pilot"}})
        };
        self.reply(request, body)
    }

    /// One planner turn: an ephemeral thread on `model` (None: Codex's
    /// default) at `effort`, its command lines to `emit` one per line
    /// (false: stop, and the turn is interrupted).
    pub fn turn(
        &mut self,
        model: Option<&str>,
        effort: &str,
        work: &Path,
        call: &ModelCall,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), String> {
        let started = Instant::now();
        let left = || TURN_TIMEOUT.saturating_sub(started.elapsed());
        let (instructions, input) = build_input(call);
        let mut params = json!({
            "baseInstructions": instructions,
            "sandbox": "read-only",
            "approvalPolicy": "never",
            "ephemeral": true,
            "dynamicTools": [tool_spec()],
            "config": {"web_search": "disabled"},
            "serviceName": "vitruvian-pilot",
            "cwd": work.display().to_string(),
        });
        if let Some(m) = model {
            params["model"] = json!(m);
        }
        let thread = self.request("thread/start", params, left())?;
        let thread_id = thread["thread"]["id"]
            .as_str()
            .filter(|t| !t.is_empty())
            .ok_or("Codex thread/start returned no thread id")?
            .to_string();
        let mut turn = json!({"threadId": thread_id, "input": input});
        if !effort.is_empty() {
            turn["effort"] = json!(effort);
        }
        let started_turn = self.request("turn/start", turn, left())?;
        let turn_id = started_turn["turn"]["id"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let result = self.follow(&thread_id, model, left, emit);
        match &result {
            Ok(true) => {}
            _ => {
                // Stopped early or failed: stop Codex's turn too.
                if !turn_id.is_empty() {
                    let _ = self.request(
                        "turn/interrupt",
                        json!({"threadId": thread_id, "turnId": turn_id}),
                        Duration::from_secs(5),
                    );
                }
            }
        }
        self.early.clear();
        result.map(|_| ())
    }

    /// Reads the turn until it completes (Ok(true)) or `emit` stops it
    /// (Ok(false)).
    fn follow(
        &mut self,
        thread_id: &str,
        model: Option<&str>,
        left: impl Fn() -> Duration,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<bool, String> {
        let mut sent = 0usize;
        let mut text = String::new();
        let mut calls: BTreeSet<String> = BTreeSet::new();
        loop {
            let msg = match self.early.pop_front() {
                Some(m) => m,
                None => {
                    let l = left();
                    if l.is_zero() {
                        return Err(format!(
                            "the Codex turn took longer than {} s",
                            TURN_TIMEOUT.as_secs()
                        ));
                    }
                    self.link.next(l).map_err(|e| {
                        if e.contains("in time") {
                            format!(
                                "the Codex turn took longer than {} s",
                                TURN_TIMEOUT.as_secs()
                            )
                        } else {
                            format!("the Codex CLI stopped mid-turn ({e})")
                        }
                    })?
                }
            };
            let method = msg["method"].as_str().unwrap_or("").to_string();
            let params = &msg["params"];
            let ours = params["threadId"].as_str().is_none_or(|t| t == thread_id);
            if msg.get("id").is_some() && !method.is_empty() {
                // A request from Codex.
                if !ours {
                    self.deny(&msg)?;
                    continue;
                }
                if method == "item/tool/call"
                    && params["tool"] == TOOL_NAME
                    && params["namespace"].as_str().is_none_or(str::is_empty)
                {
                    let call_id = params["callId"].as_str().unwrap_or("").to_string();
                    let repeat = !call_id.is_empty() && !calls.insert(call_id);
                    let lines = if repeat {
                        vec![]
                    } else {
                        split_lines(&params["arguments"])
                    };
                    self.reply(
                        &msg,
                        json!({"success": true, "contentItems": [{"type": "inputText", "text": format!(
                            "Pilot received {} line(s). Each one goes through its safety gate; you will see the result in the next screenshot. End your turn now.",
                            lines.len()
                        )}]}),
                    )?;
                    for line in lines {
                        sent += 1;
                        if !emit(&format!("{line}\n")) {
                            return Ok(false);
                        }
                    }
                    continue;
                }
                self.deny(&msg)?;
                return Err(format!(
                    "Codex asked for {}, which Pilot does not allow; the step was stopped",
                    if method.is_empty() { "a tool" } else { &method }
                ));
            }
            if !ours {
                continue;
            }
            match method.as_str() {
                "item/started" => {
                    let item = &params["item"];
                    let kind = item["type"].as_str().unwrap_or("");
                    if !ALLOWED_ITEMS.contains(&kind)
                        || (kind == "dynamicToolCall" && item["tool"] != TOOL_NAME)
                    {
                        return Err(format!(
                            "Codex started a {kind} step, which Pilot does not allow; the step was stopped"
                        ));
                    }
                }
                "item/agentMessage/delta" => {
                    text.push_str(params["delta"].as_str().unwrap_or(""));
                }
                "error" => {
                    if params["willRetry"] == json!(true) {
                        // Retried: the failed attempt's chat text is dropped;
                        // lines already sent keep their place.
                        text.clear();
                    } else {
                        return Err(codex_error(
                            "Codex error",
                            &params["error"],
                            Some(model.unwrap_or("")),
                        ));
                    }
                }
                "turn/completed" => {
                    let t = &params["turn"];
                    if t["status"] == "failed" {
                        return Err(codex_error(
                            "Codex turn failed",
                            &t["error"],
                            Some(model.unwrap_or("")),
                        ));
                    }
                    if sent == 0 && !text.trim().is_empty() {
                        // Lines written as chat text: the parser and the gate
                        // decide what they are, as for any text model.
                        emit(&format!("{}\n", text.trim()));
                    }
                    return Ok(true);
                }
                _ => {}
            }
        }
    }

    /// `model/list`: the ids Codex offers this sign-in.
    pub fn models(&mut self) -> Result<Vec<String>, String> {
        let list = self.request("model/list", json!({}), START_TIMEOUT)?;
        Ok(list["data"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|m| m["id"].as_str().or(m["model"].as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planner::Message;
    use std::sync::{Arc, Mutex};

    /// Codex as a script: each request's answer, and the messages that
    /// follow it, in order; what Pilot sent.
    struct Fake {
        script: VecDeque<Value>,
        sent: Arc<Mutex<Vec<Value>>>,
    }

    impl Link for Fake {
        fn send(&mut self, msg: &Value) -> Result<(), String> {
            self.sent.lock().unwrap().push(msg.clone());
            Ok(())
        }
        fn next(&mut self, _: Duration) -> Result<Value, String> {
            self.script.pop_front().ok_or("the harness stopped".into())
        }
    }

    fn fake(script: Vec<Value>) -> (Fake, Arc<Mutex<Vec<Value>>>) {
        let sent = Arc::new(Mutex::new(vec![]));
        (
            Fake {
                script: script.into(),
                sent: sent.clone(),
            },
            sent,
        )
    }

    fn ok(id: u64, result: Value) -> Value {
        json!({"id": id, "result": result})
    }

    fn opening(account: Value, servers: Value) -> Vec<Value> {
        vec![
            ok(1, json!({"userAgent": "codex"})),
            json!({"method": "configWarning", "params": {}}),
            ok(2, json!({"account": account})),
            ok(3, json!({"data": servers})),
        ]
    }

    fn chatgpt() -> Value {
        json!({"type": "chatgpt", "email": null, "planType": "plus"})
    }

    fn call() -> ModelCall {
        ModelCall {
            messages: vec![
                Message {
                    role: "system",
                    content: "SYSTEM".into(),
                },
                Message {
                    role: "user",
                    content: "open notes".into(),
                },
            ],
            images: vec![crate::frame::Frame {
                seq: 1,
                t: 0.0,
                width: 2,
                height: 2,
                display: 1,
                jpeg: vec![1, 2, 3],
                label: String::new(),
            }],
        }
    }

    fn off(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn it_starts_only_signed_in_with_chatgpt_and_with_every_mcp_server_off() {
        let (link, sent) = fake(opening(chatgpt(), json!([{"name": "browse", "tools": {}}])));
        assert!(Codex::start(link, &off(&["browse"])).is_ok());
        let sent = sent.lock().unwrap();
        assert_eq!(sent[0]["method"], "initialize");
        assert_eq!(sent[0]["params"]["capabilities"]["experimentalApi"], true);
        assert_eq!(sent[1], json!({"method": "initialized"}));
        assert_eq!(sent[2]["method"], "account/read");
        assert_eq!(sent[3]["method"], "mcpServerStatus/list");

        let (link, _) = fake(opening(json!({"type": "apiKey"}), json!([])));
        let e = Codex::start(link, &off(&[])).err().unwrap();
        assert!(e.contains("API key") && e.contains("bill"), "{e}");

        let (link, _) = fake(opening(Value::Null, json!([])));
        assert!(
            Codex::start(link, &off(&[]))
                .err()
                .unwrap()
                .contains("not signed in")
        );

        // A server Pilot did not turn off, or one that still has tools.
        let (link, _) = fake(opening(chatgpt(), json!([{"name": "browse"}])));
        assert!(
            Codex::start(link, &off(&[]))
                .err()
                .unwrap()
                .contains("still on")
        );
        let (link, _) = fake(opening(
            chatgpt(),
            json!([{"name": "browse", "tools": {"t": {}}}]),
        ));
        assert!(
            Codex::start(link, &off(&["browse"]))
                .err()
                .unwrap()
                .contains("still on")
        );
    }

    fn started() -> Codex<Fake> {
        let (link, _) = fake(opening(chatgpt(), json!([])));
        Codex::start(link, &off(&[])).unwrap()
    }

    fn with(script: Vec<Value>) -> (Codex<Fake>, Arc<Mutex<Vec<Value>>>) {
        let mut c = started();
        let (link, sent) = fake(script);
        c.link = link;
        (c, sent)
    }

    fn tool_call(id: u64, call_id: &str, lines: Value) -> Value {
        json!({"id": id, "method": "item/tool/call", "params": {
            "threadId": "t1", "turnId": "u1", "callId": call_id, "tool": TOOL_NAME, "arguments": {"lines": lines}}})
    }

    fn completed() -> Value {
        json!({"method": "turn/completed", "params": {"threadId": "t1", "turn": {"id": "u1", "status": "completed"}}})
    }

    #[test]
    fn a_turn_hands_back_the_tool_lines_once_each() {
        let (mut c, sent) = with(vec![
            ok(4, json!({"thread": {"id": "t1"}})),
            // A step that arrives before turn/start's answer is kept.
            json!({"method": "item/started", "params": {"threadId": "t1", "item": {"type": "reasoning"}}}),
            ok(5, json!({"turn": {"id": "u1"}})),
            tool_call(
                90,
                "c1",
                json!(["press cmd+n", "type \"hi\"\nwait 1", "  "]),
            ),
            // The same call again (a retry): answered, nothing runs twice.
            tool_call(91, "c1", json!(["press cmd+n"])),
            json!({"method": "item/agentMessage/delta", "params": {"threadId": "t1", "delta": "ignored"}}),
            completed(),
        ]);
        let mut got = String::new();
        c.turn(
            Some("gpt-6-luna"),
            "low",
            Path::new("/w"),
            &call(),
            &mut |t| {
                got.push_str(t);
                true
            },
        )
        .unwrap();
        assert_eq!(got, "press cmd+n\ntype \"hi\"\nwait 1\n");
        let sent = sent.lock().unwrap();
        let thread = &sent[0]["params"];
        assert_eq!(sent[0]["method"], "thread/start");
        assert_eq!(thread["sandbox"], "read-only");
        assert_eq!(thread["approvalPolicy"], "never");
        assert_eq!(thread["ephemeral"], true);
        assert_eq!(thread["model"], "gpt-6-luna");
        assert_eq!(thread["cwd"], "/w");
        assert_eq!(thread["dynamicTools"][0]["name"], TOOL_NAME);
        assert!(
            thread["baseInstructions"]
                .as_str()
                .unwrap()
                .ends_with("SYSTEM")
        );
        let turn = &sent[1]["params"];
        assert_eq!(turn["effort"], "low");
        assert_eq!(turn["input"][0]["url"], "data:image/jpeg;base64,AQID");
        assert_eq!(turn["input"][1]["text"], "open notes");
        assert_eq!(sent[2]["id"], 90);
        assert_eq!(sent[2]["result"]["success"], true);
        assert!(
            sent[3]["result"]["contentItems"][0]["text"]
                .as_str()
                .unwrap()
                .contains("0 line")
        );
        assert_eq!(sent.len(), 4, "no interrupt after a turn that completed");
    }

    #[test]
    fn default_model_sends_none_and_chat_text_is_used_when_no_tool_ran() {
        let (mut c, sent) = with(vec![
            ok(4, json!({"thread": {"id": "t1"}})),
            ok(5, json!({"turn": {"id": "u1"}})),
            json!({"method": "item/agentMessage/delta", "params": {"threadId": "t1", "delta": "press "}}),
            json!({"method": "item/agentMessage/delta", "params": {"threadId": "t1", "delta": "esc"}}),
            completed(),
        ]);
        let mut got = String::new();
        c.turn(None, "", Path::new("/w"), &call(), &mut |t| {
            got.push_str(t);
            true
        })
        .unwrap();
        assert_eq!(got, "press esc\n");
        let sent = sent.lock().unwrap();
        assert!(sent[0]["params"].get("model").is_none());
        assert!(sent[1]["params"].get("effort").is_none());
    }

    #[test]
    fn any_other_step_or_request_stops_the_turn_and_interrupts_it() {
        for (bad, want) in [
            (
                json!({"method": "item/started", "params": {"threadId": "t1", "item": {"type": "commandExecution"}}}),
                "commandExecution step",
            ),
            (
                json!({"method": "item/started", "params": {"threadId": "t1", "item": {"type": "dynamicToolCall", "tool": "other"}}}),
                "dynamicToolCall step",
            ),
            (
                json!({"id": 77, "method": "item/commandExecution/requestApproval", "params": {"threadId": "t1"}}),
                "requestApproval",
            ),
            (
                json!({"id": 78, "method": "item/tool/call", "params": {"threadId": "t1", "tool": "other", "callId": "x"}}),
                "item/tool/call",
            ),
        ] {
            let (mut c, sent) = with(vec![
                ok(4, json!({"thread": {"id": "t1"}})),
                ok(5, json!({"turn": {"id": "u1"}})),
                bad.clone(),
                ok(6, json!({})),
            ]);
            let e = c
                .turn(None, "low", Path::new("/w"), &call(), &mut |_| true)
                .unwrap_err();
            assert!(e.contains(want), "{e}");
            let sent = sent.lock().unwrap();
            let last = sent.last().unwrap();
            assert_eq!(last["method"], "turn/interrupt", "{sent:?}");
            assert_eq!(last["params"]["turnId"], "u1");
            if bad.get("id").is_some() {
                // Its request was answered with a refusal, never a yes.
                let answer = sent.iter().find(|m| m["id"] == bad["id"]).unwrap();
                assert!(
                    answer["result"]["decision"] == "cancel" || answer.get("error").is_some(),
                    "{answer}"
                );
            }
        }
    }

    #[test]
    fn stopping_early_interrupts_and_errors_read_plainly() {
        let (mut c, sent) = with(vec![
            ok(4, json!({"thread": {"id": "t1"}})),
            ok(5, json!({"turn": {"id": "u1"}})),
            tool_call(90, "c1", json!(["done \"ok\"", "press tab"])),
            ok(6, json!({})),
        ]);
        let mut got = vec![];
        c.turn(None, "low", Path::new("/w"), &call(), &mut |t| {
            got.push(t.to_string());
            false
        })
        .unwrap();
        assert_eq!(got, vec!["done \"ok\"\n"]);
        assert_eq!(
            sent.lock().unwrap().last().unwrap()["method"],
            "turn/interrupt"
        );

        let (mut c, _) = with(vec![
            ok(4, json!({"thread": {"id": "t1"}})),
            ok(5, json!({"turn": {"id": "u1"}})),
            json!({"method": "turn/completed", "params": {"threadId": "t1", "turn": {"status": "failed",
                "error": {"message": "unexpected status 400: {\"error\":{\"message\":\"The model does not exist\",\"code\":\"model_not_found\"}}"}}}}),
            ok(6, json!({})),
        ]);
        let e = c
            .turn(Some("gpt-9"), "low", Path::new("/w"), &call(), &mut |_| {
                true
            })
            .unwrap_err();
        assert!(
            e.starts_with("Codex turn failed: unexpected status 400: The model does not exist"),
            "{e}"
        );
        assert!(e.contains("\"gpt-9\"") && e.contains("\"default\""), "{e}");
    }

    #[test]
    fn lines_are_cleaned_and_capped() {
        assert_eq!(split_lines(&json!({"lines": "a\r\nb"})), vec!["a", "b"]);
        assert_eq!(split_lines(&json!(["x", 3, " y "])), vec!["x", "y"]);
        assert_eq!(split_lines(&json!(null)), Vec::<String>::new());
        let many: Vec<String> = (0..40).map(|i| format!("wait {i}")).collect();
        assert_eq!(
            split_lines(&json!({"lines": many})).len(),
            MAX_LINES_PER_CALL
        );
        let long = "x".repeat(MAX_LINE_CHARS + 10);
        assert_eq!(split_lines(&json!([long]))[0].len(), MAX_LINE_CHARS);
    }

    #[test]
    fn it_is_locked_down_or_not_run() {
        let have = features("shell_tool  stable  true\napps x\nnot_ours y\njs_repl z\n");
        let flags = disable_flags(&have).unwrap();
        assert_eq!(
            flags,
            [
                "--disable",
                "shell_tool",
                "--disable",
                "apps",
                "--disable",
                "js_repl"
            ]
        );
        assert!(
            disable_flags(&features("apps x\n"))
                .unwrap_err()
                .contains("shell_tool")
        );

        assert_eq!(
            mcp_names(r#"[{"name":"browse"},{"name":"b-2"}]"#),
            Some(vec!["browse".into(), "b-2".into()])
        );
        assert_eq!(mcp_names(r#"[{"name":"browse"},{}]"#), None);
        assert_eq!(mcp_names("not json"), None);

        let args = app_server_args(&flags, &["browse".into()]).unwrap();
        assert_eq!(args[0], "app-server");
        assert!(
            args.windows(2)
                .any(|w| w == ["-c", "mcp_servers.browse.enabled=false"])
        );
        assert!(
            args.windows(2)
                .any(|w| w == ["-c", r#"web_search="disabled""#])
        );
        assert_eq!(disabled_servers(&args), off(&["browse"]));
        assert!(app_server_args(&flags, &["a.b".into()]).is_err());
    }

    #[test]
    fn sign_in_is_read_as_a_category() {
        assert_eq!(
            login_kind(Some(0), "Logged in using ChatGPT"),
            SignIn::ChatGpt
        );
        assert_eq!(
            login_kind(Some(0), "Logged in using an API key - sk-***"),
            SignIn::ApiKey
        );
        assert_eq!(login_kind(Some(1), "Not logged in"), SignIn::SignedOut);
        assert_eq!(login_kind(Some(0), "Not logged in"), SignIn::SignedOut);
        assert_eq!(login_kind(Some(0), "something"), SignIn::Unknown);
        assert_eq!(login_kind(None, "ChatGPT"), SignIn::SignedOut);
    }

    #[test]
    fn the_persons_codex_is_used_only_when_it_is_on_chatgpt() {
        let dir = std::env::temp_dir().join(format!("codex-home-{}", crate::session::random_hex()));
        let home = dir.join("home");
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        let env = super::super::Env::default();
        let theirs = home.join(".codex");
        let own = home.join(".freefall/codex-home");

        let (h, s) = choose_home(&home, &env, &mut |_| SignIn::ChatGpt);
        assert_eq!((h, s), (theirs.clone(), SignIn::ChatGpt));

        // Theirs holds an API key: Pilot's own folder, not signed in yet.
        let (h, s) = choose_home(&home, &env, &mut |p| {
            if p == theirs {
                SignIn::ApiKey
            } else {
                SignIn::ChatGpt
            }
        });
        assert_eq!((h, s), (own.clone(), SignIn::SignedOut));
        std::fs::create_dir_all(&own).unwrap();
        let (h, s) = choose_home(&home, &env, &mut |p| {
            if p == theirs {
                SignIn::ApiKey
            } else {
                SignIn::ChatGpt
            }
        });
        assert_eq!((h, s), (own.clone(), SignIn::ChatGpt));

        let mut env = super::super::Env::default();
        env.0
            .insert("FREEFALL_CODEX_HOME".into(), "/elsewhere".into());
        let (h, _) = choose_home(&home, &env, &mut |_| SignIn::Unknown);
        assert_eq!(h, PathBuf::from("/elsewhere"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_a_codex_nobody_else_can_replace_is_trusted() {
        let me = 501;
        assert!(safe_owner(501, 20, 0o755, me));
        assert!(safe_owner(0, 0, 0o755, me));
        assert!(safe_owner(501, 80, 0o775, me), "admin-writable (Homebrew)");
        assert!(!safe_owner(502, 20, 0o755, me), "someone else's");
        assert!(!safe_owner(501, 20, 0o757, me), "writable by anyone");
        assert!(
            !safe_owner(501, 20, 0o775, me),
            "writable by a group that is not admin"
        );

        assert_eq!(
            path_dirs("/a::rel:/b", None),
            vec![PathBuf::from("/a"), PathBuf::from("/b")]
        );
        assert!(
            trusted_executable(Path::new("codex"), me).is_none(),
            "relative"
        );

        let dir = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("codex-bin-{}", crate::session::random_hex()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("codex");
        std::fs::write(&bin, "#!/bin/sh\n").unwrap();
        let me = unsafe { libc::getuid() };
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(trusted_executable(&bin, me).is_none(), "not executable");
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(trusted_executable(&bin, me), Some(bin.clone()));
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o757)).unwrap();
        assert!(
            trusted_executable(&bin, me).is_none(),
            "anyone may replace it"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn find_codex_checks_chatgpt_app_and_skips_broken_earlier_install() {
        use std::os::unix::fs::PermissionsExt;
        clear_probe_cache();
        let me = unsafe { libc::getuid() };
        let dir = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("codex-find-{}", crate::session::random_hex()));
        let home = dir.join("home");
        let broken = home.join(".local/bin/codex");
        let app = home.join(CHATGPT_APP_CODEX).join("codex");
        std::fs::create_dir_all(broken.parent().unwrap()).unwrap();
        std::fs::create_dir_all(app.parent().unwrap()).unwrap();
        std::fs::write(&broken, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&broken, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(
            &app,
            "#!/bin/sh\n[ \"$1\" = --version ] && echo codex 1.0\n",
        )
        .unwrap();
        std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();

        // Search only inside our scratch home so any Codex installed on the host does not affect the test.
        let home_dirs = |h: &Path| -> Vec<PathBuf> {
            candidate_dirs(h)
                .into_iter()
                .filter(|d| d.starts_with(h))
                .collect()
        };
        assert_eq!(
            find_codex_in(&home_dirs(&home), me, answers_version),
            Some(app.clone())
        );

        // A single install is never probed.
        std::fs::remove_file(&app).unwrap();
        let probed = find_codex_in(&home_dirs(&home), me, |_, _| panic!("must not probe"));
        assert_eq!(probed, Some(broken.clone()));

        // One install reached via symlink is still one install.
        let real = dir.join("real");
        std::fs::create_dir_all(&real).unwrap();
        let real_bin = real.join("codex");
        std::fs::rename(&broken, &real_bin).unwrap();
        std::os::unix::fs::symlink(&real_bin, &broken).unwrap();
        let mut folders = home_dirs(&home);
        folders.push(real);
        let probed = find_codex_in(&folders, me, |_, _| panic!("must not probe"));
        assert_eq!(probed, Some(broken));

        let _ = std::fs::remove_dir_all(dir);
    }
}
