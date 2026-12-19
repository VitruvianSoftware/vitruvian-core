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

//! The agent harnesses Pilot plans with on the person's own sign-in:
//! `agy:<model>` (Antigravity), `copilot:<model>` (GitHub Copilot CLI) and
//! `claude-code:<model>` (Claude Code). Pilot's own: Freefall has none.
//!
//! A harness is an agent: it can run commands, read files and fetch pages by
//! itself, before Pilot's safety gate sees anything, and its settings cannot
//! be trusted to turn that off (measured 2026-12-18: agy, with plan mode, its
//! sandbox, every tool set to review and a deny-all list, still read a file
//! outside its folder and fetched a page). So each runs under a macOS
//! sandbox (`sandbox-exec`, [`Sandbox::profile`]):
//!
//! - it may start no program but its own and Apple's `security` (its
//!   Keychain sign-in): no shell, so no command runs;
//! - it may read only system files, its own folders and an empty working
//!   folder, and write only its own folders and that one;
//! - it may never open a credential file (tokens, credentials, secrets,
//!   account lists) in any folder.
//!
//! On top of the sandbox each is started with its own tools off or held for
//! review (Pilot refuses every review), and with no MCP servers: agy with
//! every tool set to review; Copilot with no available tools, no built-in or
//! configured MCP servers and no custom instructions; Claude Code with no
//! tools, no MCP servers and no settings. It still reaches the network (it
//! must, to reach the model): the screen it is shown goes to its vendor as
//! with any cloud model.
//!
//! agy and Copilot speak the Agent Client Protocol: each call is one session
//! (opened, put in plan mode, prompted, closed), since the brain sends the
//! whole context every turn. Claude Code runs once per call in print mode
//! (stream-json in and out), about a second.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{Value, json};

use crate::planner::ModelCall;

/// The walls a harness runs inside: what it may start, read and write.
/// Every path is resolved (links followed), as the sandbox compares them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sandbox {
    /// Programs it may start (its own; `security` is always allowed).
    pub exec: Vec<PathBuf>,
    /// Folders it may read, and the files it may read beside them.
    pub read: Vec<PathBuf>,
    pub read_files: Vec<PathBuf>,
    /// Folders it may write (its working folder among them), and files.
    pub write: Vec<PathBuf>,
    pub write_files: Vec<PathBuf>,
}

/// A path as an SBPL string literal.
fn lit(p: &Path) -> String {
    let s = p
        .display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!("\"{s}\"")
}

impl Sandbox {
    /// The SBPL profile.
    pub fn profile(&self) -> String {
        let mut p = String::from(
            "(version 1)\n(allow default)\n\
             ; No commands: only its own program, and Apple's security tool for its Keychain sign-in.\n\
             (deny process-exec)\n",
        );
        let mut exec: Vec<String> = self.exec.iter().map(|e| lit(e)).collect();
        exec.push(lit(Path::new("/usr/bin/security")));
        p.push_str(&format!(
            "(allow process-exec {})\n",
            exec.iter()
                .map(|e| format!("(literal {e})"))
                .collect::<Vec<_>>()
                .join(" ")
        ));
        p.push_str(
            "; Files: system ones and the harness's own; nothing else of the person's.\n\
             (deny file-read* (subpath \"/Users\") (subpath \"/private/tmp\") (subpath \"/private/var/folders\") (subpath \"/Volumes\"))\n",
        );
        let mut reads: Vec<String> = vec!["(literal \"/Users\")".into()];
        reads.extend(
            self.read
                .iter()
                .chain(&self.write)
                .map(|d| format!("(subpath {})", lit(d))),
        );
        reads.extend(
            self.read_files
                .iter()
                .chain(&self.write_files)
                .chain(&self.exec)
                .map(|f| format!("(literal {})", lit(f))),
        );
        p.push_str(&format!("(allow file-read* {})\n", reads.join(" ")));
        p.push_str(
            "; Looking a path up through a link: stat only, never contents or listings.\n\
             (allow file-read-metadata)\n\
             (deny file-write* (subpath \"/Users\") (subpath \"/private/tmp\") (subpath \"/private/var/folders\") (subpath \"/Volumes\"))\n",
        );
        let writes: Vec<String> = self
            .write
            .iter()
            .map(|d| format!("(subpath {})", lit(d)))
            .chain(
                self.write_files
                    .iter()
                    .map(|f| format!("(literal {})", lit(f))),
            )
            .collect();
        if !writes.is_empty() {
            p.push_str(&format!("(allow file-write* {})\n", writes.join(" ")));
        }
        p.push_str(
            "; Never a credential file: tokens, credentials, secrets, accounts.\n\
             (deny file-read* file-write* (regex #\"/[^/]*([Tt][Oo][Kk][Ee][Nn]|[Cc][Rr][Ee][Dd]|[Ss][Ee][Cc][Rr][Ee][Tt]|[Oo][Aa][Uu][Tt][Hh]|[Aa][Cc][Cc][Oo][Uu][Nn][Tt][Ss])[^/]*$\"))\n",
        );
        p
    }
}

/// agy's settings for these sessions only: every tool waits for a review
/// (Pilot refuses each one), on top of the sandbox.
pub const SETTINGS: &str = r#"{"toolPermission":"request-review"}"#;

/// How long one call may take, from opening its session to the reply's end.
const CALL_TIMEOUT: Duration = Duration::from_secs(90);
/// How long agy may take to answer `initialize`.
const START_TIMEOUT: Duration = Duration::from_secs(30);

/// The harnesses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Agy,
    Copilot,
    ClaudeCode,
    /// `chatgpt:` (`codex:`): the ChatGPT plan through Codex ([`super::codex`]).
    Codex,
}

impl Kind {
    /// The spec vendor that names it.
    pub fn from_vendor(vendor: &str) -> Option<Kind> {
        match vendor {
            "agy" => Some(Kind::Agy),
            "copilot" => Some(Kind::Copilot),
            "claude-code" => Some(Kind::ClaudeCode),
            "chatgpt" | "codex" => Some(Kind::Codex),
            _ => None,
        }
    }

    pub fn vendor(self) -> &'static str {
        match self {
            Kind::Agy => "agy",
            Kind::Copilot => "copilot",
            Kind::ClaudeCode => "claude-code",
            Kind::Codex => "chatgpt",
        }
    }
}

/// How a harness is started and spoken to.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub kind: Kind,
    pub program: PathBuf,
    /// Its arguments: once for an ACP harness, per call for Claude Code.
    pub args: Vec<String>,
    pub sandbox: Sandbox,
    pub work: PathBuf,
    /// Environment it is started with besides TMPDIR (its working folder).
    pub env: Vec<(String, String)>,
    /// Started with only what it needs of the brain's environment (no API
    /// keys): Codex, as Freefall starts it.
    pub clean_env: bool,
}

/// Copilot's plan mode in its ACP session modes.
pub const COPILOT_PLAN: &str = "https://agentclientprotocol.com/protocol/session-modes#plan";

fn resolve(p: PathBuf, what: &str) -> Result<PathBuf, String> {
    p.canonicalize()
        .map_err(|_| format!("{what} is not installed at {}", p.display()))
}

/// The newest file matching `*/node_modules/<rel>` under `dir` (npx's cache).
fn newest_in_npx(dir: &Path, rel: &str) -> Option<PathBuf> {
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path().join("node_modules").join(rel))
        .filter(|p| p.is_file())
        .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
        .collect();
    found.sort();
    found.pop().map(|(_, p)| p)
}

/// The names of the MCP servers Copilot's own config adds.
pub fn copilot_mcp_servers(config: &str) -> Vec<String> {
    serde_json::from_str::<Value>(config)
        .ok()
        .and_then(|v| {
            v["mcpServers"]
                .as_object()
                .map(|m| m.keys().cloned().collect())
        })
        .unwrap_or_default()
}

/// Copilot's arguments: its ACP server on `model`, with no available tools,
/// no built-in MCP servers, none of those its config (`mcp_config`) adds,
/// and no custom instructions.
pub fn copilot_args(model: &str, mcp_config: &str) -> Vec<String> {
    let mut args: Vec<String> = [
        "--acp",
        "--model",
        model,
        "--available-tools",
        "--disable-builtin-mcps",
        "--no-custom-instructions",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for name in copilot_mcp_servers(mcp_config) {
        args.extend(["--disable-mcp-server".into(), name]);
    }
    args
}

/// Claude Code's arguments for one call: print mode, stream-json in and
/// out, no tools, no MCP servers, no settings, no slash commands, nothing
/// kept.
pub fn claude_args(model: &str) -> Vec<String> {
    [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--tools",
        "",
        "--strict-mcp-config",
        "--mcp-config",
        r#"{"mcpServers":{}}"#,
        "--setting-sources",
        "",
        "--disable-slash-commands",
        "--no-session-persistence",
        "--model",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([model.to_string()])
    .collect()
}

impl Plan {
    /// The harness on this Mac, its links resolved. `FREEFALL_AGY_PATH`,
    /// `FREEFALL_COPILOT_PATH` and `FREEFALL_CLAUDE_PATH` name the program.
    pub fn find(kind: Kind, model: &str, env: &super::Env, work: PathBuf) -> Result<Plan, String> {
        let home = env
            .get("HOME")
            .map(PathBuf::from)
            .ok_or("a harness needs HOME to find its sign-in")?;
        let home = home.canonicalize().unwrap_or(home);
        let keychains = home.join("Library/Keychains");
        let own = |rel: &str, what: &str| {
            home.join(rel)
                .canonicalize()
                .map_err(|_| format!("{what} has no ~/{rel}: run it once and sign in"))
        };
        match kind {
            Kind::Agy => {
                let program = resolve(
                    env.get("FREEFALL_AGY_PATH")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| home.join(".local/bin/agy")),
                    "agy",
                )?;
                let gemini = own(".gemini", "agy")?;
                Ok(Plan {
                    kind,
                    args: vec![
                        "--no-server".into(),
                        "--settings".into(),
                        SETTINGS.into(),
                        "acp".into(),
                    ],
                    sandbox: Sandbox {
                        exec: vec![program.clone()],
                        read: vec![keychains],
                        read_files: links(&home, &[".gemini"]),
                        write: vec![gemini, work.clone()],
                        write_files: vec![],
                    },
                    program,
                    work,
                    env: vec![],
                    clean_env: false,
                })
            }
            Kind::Copilot => {
                let program = match env.get("FREEFALL_COPILOT_PATH") {
                    Some(p) => resolve(PathBuf::from(p), "Copilot")?,
                    None => newest_in_npx(
                        &home.join(".npm/_npx"),
                        "@github/copilot-darwin-arm64/copilot",
                    )
                    .ok_or("the Copilot CLI is not installed: run `npx copilot` once and sign in")?
                    .canonicalize()
                    .map_err(|e| e.to_string())?,
                };
                let dir = own(".copilot", "Copilot")?;
                let config =
                    std::fs::read_to_string(dir.join("mcp-config.json")).unwrap_or_default();
                let args = copilot_args(model, &config);
                let package = program.parent().map(Path::to_path_buf).unwrap_or_default();
                // It unpacks itself into its own cache before it starts.
                let cache = home.join("Library/Caches/copilot");
                let _ = std::fs::create_dir_all(&cache);
                let cache = cache.canonicalize().unwrap_or(cache);
                Ok(Plan {
                    kind,
                    args,
                    sandbox: Sandbox {
                        // It asks the GitHub CLI for the signed-in account;
                        // still no shell, so its own tools cannot start it.
                        exec: std::iter::once(program.clone())
                            .chain(
                                ["/opt/homebrew/bin/gh", "/usr/local/bin/gh"]
                                    .iter()
                                    .filter_map(|p| Path::new(p).canonicalize().ok()),
                            )
                            .collect(),
                        read: vec![keychains, package],
                        // It signs in as the GitHub CLI does: its hosts and
                        // config files (and the Keychain).
                        read_files: links(&home, &[".copilot"])
                            .into_iter()
                            .chain(["hosts.yml", "config.yml"].iter().flat_map(|f| {
                                let p = home.join(".config/gh").join(f);
                                let real = p.canonicalize().ok();
                                std::iter::once(p).chain(real)
                            }))
                            .collect(),
                        write: vec![dir, cache, work.clone()],
                        write_files: vec![],
                    },
                    program,
                    work,
                    env: vec![],
                    clean_env: false,
                })
            }
            Kind::ClaudeCode => {
                let program = resolve(
                    env.get("FREEFALL_CLAUDE_PATH")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| PathBuf::from("/opt/homebrew/bin/claude")),
                    "Claude Code",
                )?;
                let dir = own(".claude", "Claude Code")?;
                let install = program.parent().map(Path::to_path_buf).unwrap_or_default();
                let config = home.join(".claude.json");
                Ok(Plan {
                    kind,
                    args: claude_args(model),
                    sandbox: Sandbox {
                        exec: vec![program.clone()],
                        read: vec![keychains, install],
                        read_files: links(&home, &[".claude"]),
                        write: vec![dir, work.clone()],
                        write_files: vec![config.clone(), config.with_extension("json.backup")],
                    },
                    env: vec![(
                        // Its scratch folder, not /tmp/claude-<uid> (shared).
                        "CLAUDE_CODE_TMPDIR".into(),
                        work.join("tmp").display().to_string(),
                    )],
                    program,
                    work,
                    clean_env: false,
                })
            }
            Kind::Codex => codex_plan(model, env, &home, work),
        }
    }

    /// `sandbox-exec -f <profile> <program> <args>`.
    pub fn command(&self, profile: &Path) -> Vec<String> {
        let mut args = vec![
            "/usr/bin/sandbox-exec".to_string(),
            "-f".into(),
            profile.display().to_string(),
            self.program.display().to_string(),
        ];
        args.extend(self.args.iter().cloned());
        args
    }
}

/// The links on the way to a harness's folders (`~/.gemini` and the like),
/// unresolved: a lookup reads them before it reaches the folder.
fn links(home: &Path, rels: &[&str]) -> Vec<PathBuf> {
    rels.iter().map(|r| home.join(r)).collect()
}

/// What Codex keeps of the brain's environment (Freefall's `_ENV_KEEP`):
/// enough to run and reach the network, never a key.
pub fn keep_env(name: &str) -> bool {
    const KEEP: &[&str] = &[
        "HOME",
        "USER",
        "LOGNAME",
        "SHELL",
        "LANG",
        "TERM",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "NO_PROXY",
        "ALL_PROXY",
        "https_proxy",
        "http_proxy",
        "no_proxy",
        "all_proxy",
        "__CF_USER_TEXT_ENCODING",
    ];
    KEEP.contains(&name) || name.starts_with("LC_")
}

/// Codex run from `program` (the native binary) on the Codex folder
/// `codex_home`, under its sandbox: its own program (and `extra_exec`),
/// its package and that folder, nothing else of the person's.
pub fn codex_run(
    program: &Path,
    codex_home: &Path,
    home: &Path,
    work: &Path,
    args: Vec<String>,
    extra_exec: &[&str],
) -> Plan {
    let real_home = codex_home
        .canonicalize()
        .unwrap_or_else(|_| codex_home.to_path_buf());
    // vendor/<triple>/bin/codex: the package's files beside it.
    let package = program
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_default();
    Plan {
        kind: Kind::Codex,
        program: program.to_path_buf(),
        args,
        sandbox: Sandbox {
            exec: std::iter::once(program.to_path_buf())
                .chain(extra_exec.iter().map(PathBuf::from))
                .collect(),
            read: vec![home.join("Library/Keychains"), package],
            read_files: vec![codex_home.to_path_buf()],
            write: vec![real_home.clone(), work.to_path_buf()],
            write_files: vec![],
        },
        work: work.to_path_buf(),
        env: vec![("CODEX_HOME".into(), real_home.display().to_string())],
        clean_env: true,
    }
}

/// A one-off Codex command under its sandbox: (exit code, stdout,
/// stderr), or None when it did not start or finish in `timeout`.
pub fn run_once(plan: &Plan, timeout: Duration) -> Option<(Option<i32>, String, String)> {
    let mut child = start_sandboxed(plan).ok()?;
    drop(child.stdin.take());
    let mut out = child.stdout.take()?;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut out, &mut s);
        let _ = tx.send(s);
    });
    let Ok(stdout) = rx.recv_timeout(timeout) else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    let code = child.wait().ok().and_then(|s| s.code());
    let stderr = std::fs::read_to_string(plan.work.join("stderr.log")).unwrap_or_default();
    Some((code, stdout, stderr))
}

/// Where Codex is and which folder it plans on.
pub struct CodexSetup {
    pub program: PathBuf,
    pub codex_home: PathBuf,
    pub sign_in: super::codex::SignIn,
}

/// Finds Codex and the Codex folder to use (see [`super::codex::choose_home`]),
/// each folder's sign-in read with `codex login status` under the sandbox.
pub fn codex_setup(env: &super::Env, home: &Path, work: &Path) -> Result<CodexSetup, String> {
    use super::codex;
    // SAFETY: getuid cannot fail.
    let me = unsafe { libc::getuid() };
    let found = codex::find_codex(env, home, me).ok_or(codex::INSTALL_HINT)?;
    let program = codex::native(&found, me).ok_or(codex::INSTALL_HINT)?;
    let (codex_home, sign_in) = codex::choose_home(home, env, &mut |h| {
        let plan = codex_run(
            &program,
            h,
            home,
            work,
            vec!["login".into(), "status".into()],
            &[],
        );
        run_once(&plan, Duration::from_secs(15))
            .map(|(code, out, err)| codex::login_kind(code, &format!("{out}\n{err}")))
            .unwrap_or(codex::SignIn::Unknown)
    });
    Ok(CodexSetup {
        program,
        codex_home,
        sign_in,
    })
}

/// The locked-down `codex app-server` for `setup`: features this Codex has
/// turned off, every MCP server in its config off.
pub fn codex_server(setup: &CodexSetup, home: &Path, work: &Path) -> Result<Plan, String> {
    use super::codex;
    let run = |args: Vec<String>| {
        run_once(
            &codex_run(&setup.program, &setup.codex_home, home, work, args, &[]),
            Duration::from_secs(15),
        )
    };
    let (_, out, _) = run(vec!["features".into(), "list".into()])
        .ok_or("could not list Codex's features, so Pilot cannot turn them off")?;
    let flags = codex::disable_flags(&codex::features(&out))?;
    let mut list: Vec<String> = flags.clone();
    list.extend(["mcp".into(), "list".into(), "--json".into()]);
    let names = run(list)
        .filter(|(code, _, _)| *code == Some(0))
        .and_then(|(_, out, _)| codex::mcp_names(out.trim()))
        .ok_or("could not list Codex MCP servers, so Pilot cannot turn them off")?;
    let args = codex::app_server_args(&flags, &names)?;
    Ok(codex_run(
        &setup.program,
        &setup.codex_home,
        home,
        work,
        args,
        &[],
    ))
}

fn codex_plan(_model: &str, env: &super::Env, home: &Path, work: PathBuf) -> Result<Plan, String> {
    let setup = codex_setup(env, home, &work)?;
    match setup.sign_in {
        super::codex::SignIn::ChatGpt => codex_server(&setup, home, &work),
        super::codex::SignIn::ApiKey => Err(format!(
            "Codex is signed in with an API key, not a ChatGPT plan, so Pilot will not use it (it would bill the key). {}",
            super::codex::SIGN_IN_HINT
        )),
        _ => Err(format!(
            "Codex is not signed in with ChatGPT. {}",
            super::codex::SIGN_IN_HINT
        )),
    }
}

/// One way to talk to agy: JSON-RPC messages, one per line.
pub trait Link: Send {
    fn send(&mut self, msg: &Value) -> Result<(), String>;
    /// The next message agy sent, waiting at most `timeout`.
    fn next(&mut self, timeout: Duration) -> Result<Value, String>;
}

/// agy under its sandbox, as a child process.
struct Process {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
}

impl Link for Process {
    fn send(&mut self, msg: &Value) -> Result<(), String> {
        let mut line = msg.to_string();
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("the harness stopped: {e}"))
    }

    fn next(&mut self, timeout: Duration) -> Result<Value, String> {
        loop {
            match self.lines.recv_timeout(timeout) {
                Ok(line) => {
                    // A line that is not a message (a log line) is skipped.
                    if let Ok(v) = serde_json::from_str::<Value>(&line) {
                        return Ok(v);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    return Err("the harness did not answer in time".into());
                }
                Err(RecvTimeoutError::Disconnected) => return Err("the harness stopped".into()),
            }
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts agy under its sandbox, in `paths.work`, with the profile written
/// there.
fn start_sandboxed(plan: &Plan) -> Result<Child, String> {
    let log = std::fs::File::create(plan.work.join("stderr.log"))
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null());
    start_sandboxed_with(plan, log)
}

/// [`start_sandboxed`] with its stderr sent to `stderr`.
fn start_sandboxed_with(plan: &Plan, stderr: Stdio) -> Result<Child, String> {
    std::fs::create_dir_all(plan.work.join("tmp"))
        .map_err(|e| format!("the harness's folder: {e}"))?;
    let profile = plan.work.join("harness.sb");
    std::fs::write(&profile, plan.sandbox.profile())
        .map_err(|e| format!("the harness's sandbox: {e}"))?;
    let args = plan.command(&profile);
    let mut cmd = Command::new(&args[0]);
    if plan.clean_env {
        cmd.env_clear()
            .envs(std::env::vars().filter(|(k, _)| keep_env(k)));
    }
    cmd.args(&args[1..])
        .current_dir(&plan.work)
        .env("TMPDIR", plan.work.join("tmp"))
        // Atrium starts tools without Homebrew on PATH; a harness looks up
        // its helpers (Copilot's gh) there. The sandbox still decides what
        // may start.
        .env("PATH", "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin")
        .envs(plan.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // What it prints to stderr stays in its folder (kept with
        // FREEFALL_HARNESS_KEEP=1) for a person to read.
        .stderr(stderr)
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", plan.kind.vendor()))
}

/// Starts an ACP harness under its sandbox, in its working folder.
fn spawn(plan: &Plan) -> Result<Process, String> {
    let mut child = start_sandboxed(plan)?;
    let stdin = child.stdin.take().ok_or("the harness has no input")?;
    let stdout = child.stdout.take().ok_or("the harness has no output")?;
    let (tx, lines) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(l) => {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    Ok(Process {
        child,
        stdin,
        lines,
    })
}

/// A connection to agy: the link and the next request id.
pub struct Acp<L: Link> {
    link: L,
    next_id: u64,
}

impl<L: Link> Acp<L> {
    /// `initialize`: agy must take images in a prompt.
    pub fn start(link: L) -> Result<Acp<L>, String> {
        let mut acp = Acp { link, next_id: 0 };
        let init = acp.request(
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {}}),
            START_TIMEOUT,
            &mut |_| true,
        )?;
        if init["agentCapabilities"]["promptCapabilities"]["image"] != json!(true) {
            return Err("this harness cannot take screenshots in a prompt".into());
        }
        Ok(acp)
    }

    /// One request; `on_update` gets each `session/update` that arrives
    /// before its answer, and answers false to cancel the turn. agy's own
    /// requests are answered: a tool's permission is always refused, and
    /// anything else is not offered.
    fn request(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
        on_update: &mut dyn FnMut(&Value) -> bool,
    ) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.link
            .send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let deadline = Instant::now() + timeout;
        let mut cancelled = false;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("the harness did not answer {method} in time"));
            }
            let msg = self.link.next(left)?;
            if msg.get("method").is_some() && msg.get("id").is_some() {
                let reply = if msg["method"] == "session/request_permission" {
                    json!({"jsonrpc": "2.0", "id": msg["id"], "result": {"outcome": {"outcome": "cancelled"}}})
                } else {
                    json!({"jsonrpc": "2.0", "id": msg["id"], "error": {"code": -32601, "message": "not offered by Vitruvian Pilot"}})
                };
                self.link.send(&reply)?;
                continue;
            }
            if msg["method"] == "session/update" {
                if !cancelled && !on_update(&msg["params"]) {
                    cancelled = true;
                    let session = msg["params"]["sessionId"].clone();
                    self.link.send(&json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session}}))?;
                }
                continue;
            }
            if msg["id"] == json!(id) {
                if let Some(e) = msg.get("error") {
                    let why = e["message"].as_str().unwrap_or("an error");
                    return Err(format!(
                        "the harness refused {method}: {}",
                        why.chars().take(200).collect::<String>()
                    ));
                }
                return Ok(msg["result"].clone());
            }
        }
    }

    /// One planner turn: a session opened in `work`, on `model`, in plan
    /// mode; the prompt; each piece of the reply's text to `emit` (false:
    /// stop); the session closed.
    pub fn turn(
        &mut self,
        model: Option<&str>,
        mode: &str,
        work: &Path,
        call: &ModelCall,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), String> {
        let started = Instant::now();
        let left = || CALL_TIMEOUT.saturating_sub(started.elapsed());
        let session = self.request(
            "session/new",
            json!({"cwd": work.display().to_string(), "mcpServers": []}),
            left(),
            &mut |_| true,
        )?;
        let id = session["sessionId"]
            .as_str()
            .ok_or("the harness opened no session")?
            .to_string();
        let result = (|| {
            if let Some(model) = model
                && session["models"]["currentModelId"].as_str() != Some(model)
            {
                self.request(
                    "session/set_model",
                    json!({"sessionId": id, "modelId": model}),
                    left(),
                    &mut |_| true,
                )?;
            }
            self.request(
                "session/set_mode",
                json!({"sessionId": id, "modeId": mode}),
                left(),
                &mut |_| true,
            )?;
            let mut more = true;
            self.request(
                "session/prompt",
                json!({"sessionId": id, "prompt": prompt(call)}),
                left(),
                &mut |p| {
                    let u = &p["update"];
                    if more
                        && u["sessionUpdate"] == "agent_message_chunk"
                        && let Some(t) = u["content"]["text"].as_str()
                    {
                        more = emit(t);
                    }
                    more
                },
            )
            .map(|_| ())
        })();
        // Closed whatever happened: agy keeps an open session.
        let _ = self.request(
            "session/close",
            json!({"sessionId": id}),
            Duration::from_secs(10),
            &mut |_| true,
        );
        result
    }
}

/// The prompt: the system text and the turn's text as one text block (ACP
/// has no system role), then each picture.
pub fn prompt(call: &ModelCall) -> Value {
    let text = call
        .messages
        .iter()
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut blocks = vec![json!({"type": "text", "text": format!(
        "{text}\n\nUse no tools: reply with the command lines only."
    )})];
    for f in &call.images {
        blocks.push(json!({
            "type": "image",
            "mimeType": "image/jpeg",
            "data": base64::engine::general_purpose::STANDARD.encode(&f.jpeg),
        }));
    }
    Value::Array(blocks)
}

/// A new working folder `pilot-agy-<pid>-<hex>` in the temp folder, after
/// those of brains that stopped are swept.
fn work_folder() -> Result<PathBuf, String> {
    sweep(&std::env::temp_dir(), |pid| {
        // SAFETY: signal 0 only asks whether the process exists.
        unsafe { libc::kill(pid, 0) == 0 }
    });
    let work = std::env::temp_dir().join(format!(
        "pilot-agy-{}-{}",
        std::process::id(),
        crate::session::random_hex()
    ));
    // Made now and resolved: the temp folder is reached through a link
    // (/var -> /private/var), and the sandbox compares real paths.
    std::fs::create_dir_all(work.join("tmp")).map_err(|e| format!("the harness's folder: {e}"))?;
    work.canonicalize()
        .map_err(|e| format!("the harness's folder: {e}"))
}

fn home_of(env: &super::Env) -> Result<PathBuf, String> {
    let home = env
        .get("HOME")
        .map(PathBuf::from)
        .ok_or("a harness needs HOME to find its sign-in")?;
    Ok(home.canonicalize().unwrap_or(home))
}

/// `pilot-brain chatgpt status`, for the panel: whether Codex is installed
/// and signed in with ChatGPT (`signIn`: missing, chatgpt, api-key,
/// signed-out, unknown), which folder (`home`: codex or pilot), and, when
/// it is signed in, the models it offers. No turn is started.
pub fn chatgpt_status(env: &super::Env) -> Value {
    let (Ok(home), Ok(work)) = (home_of(env), work_folder()) else {
        return json!({"signIn": "unknown", "models": []});
    };
    let out = (|| {
        let Ok(setup) = codex_setup(env, &home, &work) else {
            return json!({"signIn": "missing", "models": []});
        };
        let which = if setup.codex_home == super::codex::own_home(&home, env) {
            "pilot"
        } else {
            "codex"
        };
        let mut models = vec![];
        if setup.sign_in == super::codex::SignIn::ChatGpt
            && let Ok(plan) = codex_server(&setup, &home, &work)
            && let Ok(link) = spawn(&plan)
            && let Ok(mut c) =
                super::codex::Codex::start(link, &super::codex::disabled_servers(&plan.args))
        {
            models = c.models().unwrap_or_default();
        }
        json!({"signIn": setup.sign_in.word(), "home": which, "models": models})
    })();
    let _ = std::fs::remove_dir_all(&work);
    out
}

/// `pilot-brain chatgpt login`: `codex login` on the Codex folder Pilot
/// plans with (its own unless the person's is on ChatGPT already), under
/// the sandbox, which also lets it open the sign-in page in the browser.
/// Codex saves its own sign-in; Pilot never sees it. Its output (the
/// sign-in link among it) goes to stdout.
pub fn chatgpt_login(env: &super::Env) -> Result<(), String> {
    let home = home_of(env)?;
    let work = work_folder()?;
    let result = (|| {
        let setup = codex_setup(env, &home, &work)?;
        if setup.sign_in == super::codex::SignIn::ChatGpt {
            println!("Codex is already signed in with ChatGPT.");
            return Ok(());
        }
        std::fs::create_dir_all(&setup.codex_home)
            .map_err(|e| format!("Pilot's Codex folder: {e}"))?;
        let _ = std::fs::set_permissions(
            &setup.codex_home,
            std::os::unix::fs::PermissionsExt::from_mode(0o700),
        );
        let plan = codex_run(
            &setup.program,
            &setup.codex_home,
            &home,
            &work,
            vec!["login".into()],
            &["/usr/bin/open"],
        );
        // Its words (the sign-in link is on stderr) are passed on as they
        // come, for the panel to offer the link if no browser opened.
        let mut child = start_sandboxed_with(&plan, Stdio::piped())?;
        drop(child.stdin.take());
        let (tx, rx) = channel::<()>();
        for stream in [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let tx = tx.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    println!("{line}");
                    let _ = std::io::stdout().flush();
                }
                drop(tx);
            });
        }
        drop(tx);
        let deadline = Instant::now() + Duration::from_secs(300);
        let code = loop {
            if let Ok(Some(status)) = child.try_wait() {
                break status.code();
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Codex sign-in did not finish in 5 minutes".into());
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        // Both streams read to their end.
        let _ = rx.recv_timeout(Duration::from_secs(2));
        let after = run_once(
            &codex_run(
                &setup.program,
                &setup.codex_home,
                &home,
                &work,
                vec!["login".into(), "status".into()],
                &[],
            ),
            Duration::from_secs(15),
        )
        .map(|(c, o, e)| super::codex::login_kind(c, &format!("{o}\n{e}")))
        .unwrap_or(super::codex::SignIn::Unknown);
        match after {
            super::codex::SignIn::ChatGpt => Ok(()),
            super::codex::SignIn::ApiKey => Err(
                "Codex signed in with an API key; pick Sign in with ChatGPT on the page.".into(),
            ),
            _ => Err(format!(
                "Codex did not finish signing in with ChatGPT (exit {}).",
                code.map(|c| c.to_string()).unwrap_or("none".into())
            )),
        }
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// One harness on one model, under its sandbox: an ACP harness is started
/// on the first call and again after one fails, and its calls take turns;
/// Claude Code is started for each call.
pub struct Harness {
    pub model: String,
    plan: Plan,
    conn: Mutex<Option<Acp<Process>>>,
    codex: Mutex<Option<super::codex::Codex<Process>>>,
}

impl Harness {
    pub fn new(kind: Kind, model: &str, env: &super::Env) -> Result<Harness, String> {
        let work = work_folder()?;
        Ok(Harness {
            model: model.to_string(),
            plan: Plan::find(kind, model, env, work)?,
            conn: Mutex::new(None),
            codex: Mutex::new(None),
        })
    }

    pub fn stream(
        &self,
        call: &ModelCall,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), String> {
        if self.plan.kind == Kind::ClaudeCode {
            return claude_turn(&self.plan, call, emit);
        }
        if self.plan.kind == Kind::Codex {
            return self.codex_turn(call, emit);
        }
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        if conn.is_none() {
            *conn = Some(Acp::start(spawn(&self.plan)?)?);
        }
        let (model, mode) = match self.plan.kind {
            // agy picks the model per session; Copilot was started on it.
            Kind::Agy => (Some(self.model.as_str()), "plan"),
            _ => (None, COPILOT_PLAN),
        };
        let result =
            conn.as_mut()
                .expect("started above")
                .turn(model, mode, &self.plan.work, call, emit);
        if result.is_err() {
            // A failed call may leave the harness mid-turn: the next starts afresh.
            *conn = None;
        }
        result
    }
}

impl Harness {
    /// One ChatGPT-plan turn: the app-server is started on the first call
    /// and again after one fails; "default" asks for no model (Codex picks
    /// one the plan includes); reasoning effort is `FREEFALL_CODEX_EFFORT`
    /// (Freefall's `codex_effort`, "low"; "" = the model's own).
    fn codex_turn(
        &self,
        call: &ModelCall,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), String> {
        let mut conn = self.codex.lock().unwrap_or_else(|e| e.into_inner());
        if conn.is_none() {
            let disabled = super::codex::disabled_servers(&self.plan.args);
            *conn = Some(super::codex::Codex::start(spawn(&self.plan)?, &disabled)?);
        }
        let model =
            (!self.model.is_empty() && self.model != "default").then_some(self.model.as_str());
        let effort = std::env::var("FREEFALL_CODEX_EFFORT").unwrap_or_else(|_| "low".into());
        let result =
            conn.as_mut()
                .expect("started above")
                .turn(model, &effort, &self.plan.work, call, emit);
        if result.is_err() {
            *conn = None;
        }
        result
    }
}

/// Claude Code's input for one call: one user message, the system text and
/// the turn's text as one text block, then each picture.
pub fn claude_message(call: &ModelCall) -> Value {
    let mut content = vec![prompt(call)[0].clone()];
    for f in &call.images {
        content.push(
            json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg",
            "data": base64::engine::general_purpose::STANDARD.encode(&f.jpeg)}}),
        );
    }
    json!({"type": "user", "message": {"role": "user", "content": content}})
}

/// The reply in Claude Code's stream-json output: the `result` line's text,
/// or the error it ended with.
pub fn claude_reply(output: &str) -> Result<String, String> {
    let mut tools_seen = None;
    for line in output.lines() {
        let Ok(m) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if m["type"] == "system" && m["subtype"] == "init" {
            tools_seen = m["tools"].as_array().map(|t| t.len());
        }
        if m["type"] == "result" {
            if tools_seen.is_some_and(|n| n > 0) {
                // Started with tools after all: its reply is not trusted.
                return Err("Claude Code started with tools; Pilot uses it only with none".into());
            }
            if m["is_error"] == json!(true) {
                let why = m["result"]
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| m.to_string());
                return Err(format!(
                    "Claude Code: {}",
                    why.chars().take(200).collect::<String>()
                ));
            }
            return m["result"]
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| "Claude Code gave no reply".to_string());
        }
    }
    Err("Claude Code gave no reply".into())
}

/// One Claude Code call under its sandbox.
fn claude_turn(
    plan: &Plan,
    call: &ModelCall,
    emit: &mut dyn FnMut(&str) -> bool,
) -> Result<(), String> {
    let mut child = start_sandboxed(plan)?;
    let mut stdin = child.stdin.take().ok_or("Claude Code has no input")?;
    let input = format!("{}\n", claude_message(call));
    std::thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes());
    });
    let mut stdout = child.stdout.take().ok_or("Claude Code has no output")?;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut out = String::new();
        let _ = std::io::Read::read_to_string(&mut stdout, &mut out);
        let _ = tx.send(out);
    });
    let output = match rx.recv_timeout(CALL_TIMEOUT) {
        Ok(out) => out,
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Claude Code did not answer in time".into());
        }
    };
    let _ = child.wait();
    let reply = claude_reply(&output)?;
    emit(&reply);
    Ok(())
}

/// Removes the working folders of brains that no longer run (a brain that
/// was killed never removed its own): `pilot-agy-<pid>-<hex>` in `dir`.
pub fn sweep(dir: &Path, alive: impl Fn(i32) -> bool) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(pid) = name
            .strip_prefix("pilot-agy-")
            .and_then(|rest| rest.split('-').next())
            .and_then(|p| p.parse::<i32>().ok())
        else {
            continue;
        };
        if !alive(pid) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        if std::env::var("FREEFALL_HARNESS_KEEP").as_deref() != Ok("1") {
            let _ = std::fs::remove_dir_all(&self.plan.work);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planner::Message;
    use std::collections::VecDeque;

    /// agy as a script: what it answers to each request, in order, and
    /// what Pilot sent it.
    struct Fake {
        sent: std::sync::Arc<Mutex<Vec<Value>>>,
        replies: VecDeque<Value>,
    }

    impl Link for Fake {
        fn send(&mut self, msg: &Value) -> Result<(), String> {
            self.sent.lock().unwrap().push(msg.clone());
            Ok(())
        }
        fn next(&mut self, _: Duration) -> Result<Value, String> {
            self.replies.pop_front().ok_or("agy stopped".into())
        }
    }

    fn fake(replies: Vec<Value>) -> (Fake, std::sync::Arc<Mutex<Vec<Value>>>) {
        let sent = std::sync::Arc::new(Mutex::new(vec![]));
        (
            Fake {
                sent: sent.clone(),
                replies: replies.into(),
            },
            sent,
        )
    }

    fn ok(id: u64, result: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "result": result})
    }

    fn chunk(text: &str) -> Value {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1",
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})
    }

    fn init() -> Value {
        ok(
            1,
            json!({"agentCapabilities": {"promptCapabilities": {"image": true}}}),
        )
    }

    fn call() -> ModelCall {
        ModelCall {
            messages: vec![
                Message {
                    role: "system",
                    content: "You are Vitruvian Pilot.".into(),
                },
                Message {
                    role: "user",
                    content: "Task: open a tab".into(),
                },
            ],
            images: vec![],
        }
    }

    #[test]
    fn a_turn_opens_a_session_on_the_model_in_plan_mode_and_closes_it() {
        let (link, sent) = fake(vec![
            init(),
            ok(
                2,
                json!({"sessionId": "s1", "models": {"currentModelId": "gemini-4-neon-high"}}),
            ),
            ok(3, json!({})),
            ok(4, json!({})),
            // agy asks to run a tool: refused, and the turn goes on.
            json!({"jsonrpc": "2.0", "id": 90, "method": "session/request_permission", "params": {"sessionId": "s1"}}),
            json!({"jsonrpc": "2.0", "id": 91, "method": "fs/read_text_file", "params": {"path": "/etc/hosts"}}),
            chunk("press cmd+t\n"),
            json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1",
                "update": {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "thinking"}}}}),
            chunk("done \"opened\""),
            ok(5, json!({"stopReason": "end_turn"})),
            ok(6, json!({})),
        ]);
        let mut acp = Acp::start(link).unwrap();
        let mut text = String::new();
        acp.turn(
            Some("gemini-helium-low"),
            "plan",
            Path::new("/w"),
            &call(),
            &mut |t| {
                text.push_str(t);
                true
            },
        )
        .unwrap();
        assert_eq!(
            text, "press cmd+t\ndone \"opened\"",
            "thoughts are not the reply"
        );
        let sent = sent.lock().unwrap();
        let methods: Vec<&str> = sent.iter().filter_map(|m| m["method"].as_str()).collect();
        assert_eq!(
            methods,
            [
                "initialize",
                "session/new",
                "session/set_model",
                "session/set_mode",
                "session/prompt",
                "session/close"
            ]
        );
        assert_eq!(sent[2]["params"]["modelId"], "gemini-helium-low");
        assert_eq!(sent[3]["params"]["modeId"], "plan");
        assert_eq!(sent[1]["params"]["cwd"], "/w");
        let replies: Vec<&Value> = sent.iter().filter(|m| m.get("method").is_none()).collect();
        assert_eq!(replies[0]["id"], 90);
        assert_eq!(
            replies[0]["result"]["outcome"]["outcome"], "cancelled",
            "a tool is never allowed"
        );
        assert_eq!(replies[1]["id"], 91);
        assert!(
            replies[1]["error"].is_object(),
            "reading files is not offered"
        );
        let prompt = &sent[4]["params"]["prompt"][0]["text"];
        assert_eq!(
            prompt,
            "You are Vitruvian Pilot.\n\nTask: open a tab\n\nUse no tools: reply with the command lines only."
        );
    }

    #[test]
    fn the_model_already_current_is_not_set_again() {
        let (link, sent) = fake(vec![
            init(),
            ok(
                2,
                json!({"sessionId": "s1", "models": {"currentModelId": "gemini-4-neon-high"}}),
            ),
            ok(3, json!({})),
            ok(4, json!({"stopReason": "end_turn"})),
            ok(5, json!({})),
        ]);
        let mut acp = Acp::start(link).unwrap();
        acp.turn(
            Some("gemini-4-neon-high"),
            "plan",
            Path::new("/w"),
            &call(),
            &mut |_| true,
        )
        .unwrap();
        let sent = sent.lock().unwrap();
        assert!(!sent.iter().any(|m| m["method"] == "session/set_model"));
    }

    #[test]
    fn enough_text_cancels_the_turn_and_a_refusal_still_closes_the_session() {
        let (link, sent) = fake(vec![
            init(),
            ok(
                2,
                json!({"sessionId": "s1", "models": {"currentModelId": "m"}}),
            ),
            ok(3, json!({})),
            chunk("one\n"),
            chunk("two\n"),
            ok(4, json!({"stopReason": "cancelled"})),
            ok(5, json!({})),
        ]);
        let mut acp = Acp::start(link).unwrap();
        let mut got = vec![];
        acp.turn(Some("m"), "plan", Path::new("/w"), &call(), &mut |t| {
            got.push(t.to_string());
            false
        })
        .unwrap();
        assert_eq!(got, ["one\n"], "nothing after the brain said stop");
        let sent = sent.lock().unwrap();
        let cancels = sent
            .iter()
            .filter(|m| m["method"] == "session/cancel")
            .count();
        assert_eq!(cancels, 1);

        let (link, sent) = fake(vec![
            init(),
            ok(
                2,
                json!({"sessionId": "s1", "models": {"currentModelId": "m"}}),
            ),
            json!({"jsonrpc": "2.0", "id": 3, "error": {"code": -32000, "message": "Authentication required"}}),
            ok(4, json!({})),
        ]);
        let mut acp = Acp::start(link).unwrap();
        let err = acp
            .turn(Some("m"), "plan", Path::new("/w"), &call(), &mut |_| true)
            .unwrap_err();
        assert_eq!(
            err,
            "the harness refused session/set_mode: Authentication required"
        );
        assert_eq!(
            sent.lock().unwrap().last().unwrap()["method"],
            "session/close"
        );
    }

    #[test]
    fn an_agy_that_cannot_take_pictures_is_refused() {
        let (link, _) = fake(vec![ok(1, json!({"agentCapabilities": {}}))]);
        assert_eq!(
            Acp::start(link).err().unwrap(),
            "this harness cannot take screenshots in a prompt"
        );
    }

    #[test]
    fn a_harness_runs_under_its_sandbox_and_its_own_switches() {
        let plan = Plan {
            kind: Kind::Agy,
            program: "/a/agy".into(),
            args: vec![
                "--no-server".into(),
                "--settings".into(),
                SETTINGS.into(),
                "acp".into(),
            ],
            sandbox: Sandbox::default(),
            work: "/t/w".into(),
            env: vec![],
            clean_env: false,
        };
        assert_eq!(
            plan.command(Path::new("/t/w/harness.sb")),
            [
                "/usr/bin/sandbox-exec",
                "-f",
                "/t/w/harness.sb",
                "/a/agy",
                "--no-server",
                "--settings",
                r#"{"toolPermission":"request-review"}"#,
                "acp"
            ]
        );
        let sb = Sandbox {
            exec: vec!["/a/agy".into()],
            read: vec!["/Users/x/Library/Keychains".into()],
            read_files: vec!["/Users/x/.gemini".into()],
            write: vec!["/Users/x/.dotfile/.gemini_oauth".into(), "/t/w".into()],
            write_files: vec!["/Users/x/.claude.json".into()],
        };
        let p = sb.profile();
        // The walls (checked live against the real agents: see the module doc).
        assert!(p.contains("(deny process-exec)\n"));
        assert!(
            p.contains(r#"(allow process-exec (literal "/a/agy") (literal "/usr/bin/security"))"#)
        );
        assert!(p.contains(r#"(deny file-read* (subpath "/Users") (subpath "/private/tmp")"#));
        assert!(p.contains(r#"(deny file-write* (subpath "/Users") (subpath "/private/tmp")"#));
        assert!(p.contains(r#"(subpath "/Users/x/.dotfile/.gemini_oauth")"#));
        assert!(p.contains(r#"(allow file-write* (subpath "/Users/x/.dotfile/.gemini_oauth") (subpath "/t/w") (literal "/Users/x/.claude.json"))"#));
        assert!(p.contains("[Tt][Oo][Kk][Ee][Nn]"));
        // The deny-all comes before the allows, and the credential wall last.
        let deny = p.find("(deny file-read* (subpath").unwrap();
        let allow = p.find("(allow file-read*").unwrap();
        let creds = p.find("(deny file-read* file-write* (regex").unwrap();
        assert!(deny < allow && allow < creds);
        // A quote in a path cannot end the literal early.
        assert_eq!(lit(Path::new(r#"/a "b"\c"#)), r#""/a \"b\"\\c""#);
    }

    #[test]
    fn copilot_and_claude_code_start_with_no_tools_and_no_mcp() {
        assert_eq!(
            copilot_mcp_servers(r#"{"mcpServers": {"browse": {}, "gmail": {}}}"#).len(),
            2
        );
        let c = copilot_args("auto", r#"{"mcpServers": {"browse": {}}}"#);
        let at = |flag: &str| c.iter().position(|x| x == flag).unwrap();
        assert_eq!(c[at("--model") + 1], "auto");
        assert!(
            c[at("--available-tools") + 1].starts_with("--"),
            "an empty tool list"
        );
        assert!(c.contains(&"--disable-builtin-mcps".to_string()));
        assert!(c.contains(&"--no-custom-instructions".to_string()));
        assert_eq!(
            c[at("--disable-mcp-server") + 1],
            "browse",
            "its configured servers are off too"
        );
        assert_eq!(c[0], "--acp");
        assert!(copilot_mcp_servers("not json").is_empty());
        let a = claude_args("claude-sonnet-5-5");
        let after = |flag: &str| a[a.iter().position(|x| x == flag).unwrap() + 1].clone();
        assert_eq!(after("--tools"), "", "no tools");
        assert!(a.contains(&"--strict-mcp-config".to_string()));
        assert_eq!(
            after("--mcp-config"),
            r#"{"mcpServers":{}}"#,
            "no MCP servers"
        );
        assert_eq!(
            after("--setting-sources"),
            "",
            "no settings, so no hooks or permissions of the person's"
        );
        assert_eq!(after("--model"), "claude-sonnet-5-5");
        assert!(a.contains(&"--no-session-persistence".to_string()));
        assert_eq!(Kind::from_vendor("claude-code"), Some(Kind::ClaudeCode));
        assert_eq!(
            Kind::from_vendor("claude"),
            None,
            "claude: is Anthropic's API, not Claude Code"
        );
    }

    #[test]
    fn claude_code_replies_are_read_from_its_result_line() {
        let ok = "{\"type\":\"system\",\"subtype\":\"init\",\"tools\":[]}\n{\"type\":\"assistant\"}\n\
                  {\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"press cmd+t\\ndone \\\"ok\\\"\"}\n";
        assert_eq!(claude_reply(ok).unwrap(), "press cmd+t\ndone \"ok\"");
        let tools = "{\"type\":\"system\",\"subtype\":\"init\",\"tools\":[\"Bash\"]}\n{\"type\":\"result\",\"result\":\"x\"}\n";
        assert_eq!(
            claude_reply(tools).unwrap_err(),
            "Claude Code started with tools; Pilot uses it only with none"
        );
        let err = "{\"type\":\"result\",\"is_error\":true,\"result\":\"Not logged in\"}\n";
        assert_eq!(claude_reply(err).unwrap_err(), "Claude Code: Not logged in");
        assert_eq!(claude_reply("").unwrap_err(), "Claude Code gave no reply");
        let mut c = call();
        c.images.push(crate::frame::Frame {
            seq: 1,
            t: 0.0,
            width: 1,
            height: 1,
            display: 1,
            jpeg: vec![1, 2, 3],
            label: String::new(),
        });
        let m = claude_message(&c);
        assert_eq!(m["message"]["content"][1]["source"]["data"], "AQID");
        assert_eq!(
            m["message"]["content"][1]["source"]["media_type"],
            "image/jpeg"
        );
    }

    #[test]
    fn codex_runs_its_own_program_on_its_own_folder_with_no_keys() {
        for keep in [
            "HOME",
            "USER",
            "LANG",
            "LC_ALL",
            "HTTPS_PROXY",
            "SSL_CERT_FILE",
        ] {
            assert!(keep_env(keep), "{keep}");
        }
        for drop in [
            "OPENAI_API_KEY",
            "ANTHROPIC_API_KEY",
            "CODEX_API_KEY",
            "PATH",
            "GH_TOKEN",
            "TMPDIR",
        ] {
            assert!(!keep_env(drop), "{drop}");
        }
        let plan = codex_run(
            Path::new("/p/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin/bin/codex"),
            Path::new("/Users/x/.freefall/codex-home"),
            Path::new("/Users/x"),
            Path::new("/t/w"),
            vec!["login".into()],
            &["/usr/bin/open"],
        );
        assert!(plan.clean_env, "Codex never gets the brain's keys");
        assert_eq!(plan.kind, Kind::Codex);
        assert_eq!(
            plan.env,
            [(
                "CODEX_HOME".to_string(),
                "/Users/x/.freefall/codex-home".to_string()
            )]
        );
        assert_eq!(
            plan.sandbox.exec,
            [
                PathBuf::from(
                    "/p/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin/bin/codex"
                ),
                PathBuf::from("/usr/bin/open")
            ]
        );
        assert_eq!(
            plan.sandbox.write,
            [
                PathBuf::from("/Users/x/.freefall/codex-home"),
                PathBuf::from("/t/w")
            ]
        );
        assert_eq!(
            plan.sandbox.read,
            [
                PathBuf::from("/Users/x/Library/Keychains"),
                PathBuf::from("/p/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin")
            ]
        );
        let profile = plan.sandbox.profile();
        assert!(profile.contains("(deny process-exec)"));
        assert!(
            !profile.contains("/Users/x/.codex"),
            "the person's own Codex folder stays shut"
        );
    }

    #[test]
    fn folders_of_brains_that_stopped_are_swept() {
        let dir = std::env::temp_dir().join(format!("agy-sweep-{}", crate::session::random_hex()));
        for name in [
            "pilot-agy-111-aa",
            "pilot-agy-222-bb",
            "pilot-agy-x-cc",
            "other-333",
        ] {
            std::fs::create_dir_all(dir.join(name).join("tmp")).unwrap();
        }
        sweep(&dir, |pid| pid == 222);
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        left.sort();
        assert_eq!(left, ["other-333", "pilot-agy-222-bb", "pilot-agy-x-cc"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_picture_goes_inline_after_the_text() {
        let mut c = call();
        c.images.push(crate::frame::Frame {
            seq: 1,
            t: 0.0,
            width: 1,
            height: 1,
            display: 1,
            jpeg: vec![1, 2, 3],
            label: String::new(),
        });
        let p = prompt(&c);
        assert_eq!(
            p[1],
            json!({"type": "image", "mimeType": "image/jpeg", "data": "AQID"})
        );
    }
}
