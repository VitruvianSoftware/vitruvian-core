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

//! Installs, upgrades and checks the developer command-line tools on this
//! machine, from a checked-in allowlist (`tools/devtool/tools.json`).
//!
//! The tool shells out to the package manager that already owns each install
//! (an npm prefix, or Homebrew). It never uses sudo, never pipes a download into
//! a shell, and prints each command before it runs it.
//!
//! Exit codes: `0` done, `1` nothing to do or the check found something, `2` error.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

/// The allowlist, baked in at build time.
pub const TOOLS_JSON: &str = include_str!("../tools.json");

/// Everything went as asked.
pub const EXIT_OK: i32 = 0;
/// Nothing to do, or `status` found something that needs attention.
pub const EXIT_FINDING: i32 = 1;
/// The command could not do what was asked.
pub const EXIT_ERROR: i32 = 2;

const USAGE: &str = "\
usage: bazel run //tools/devtool -- <command> [options]

  list                          the tools it knows and how each is installed
  status [name]                 every copy on PATH, which one runs, versions, health
  install <name>                install or repair at the latest version
  upgrade <name> | --all        move to the latest version

options:
  --version X     install exactly X (npm and uv-tool tools)
  --force         reinstall even if it is current and working
  --all-copies    also repair other npm copies of the tool on PATH
  --dry-run       print the commands, run nothing that changes the machine

exit codes: 0 done, 1 nothing to do or check found something, 2 error";

// ---------------------------------------------------------------- allowlist

/// How a tool is installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// A global npm package.
    Npm,
    /// A Homebrew formula.
    Brew,
    /// A Homebrew cask.
    BrewCask,
    /// A Python CLI tool installed via `uv tool`.
    UvTool,
}

impl Method {
    fn label(self) -> &'static str {
        match self {
            Method::Npm => "npm global package",
            Method::Brew => "Homebrew formula",
            Method::BrewCask => "Homebrew cask",
            Method::UvTool => "uv Python tool",
        }
    }
}

/// One allowlisted tool.
#[derive(Clone, Debug)]
pub struct Tool {
    pub name: String,
    pub method: Method,
    pub package: String,
    pub bin: String,
    pub check: Vec<String>,
    pub note: String,
}

fn safe_word(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '@' | '/'))
}

/// Parses `tools.json`.
pub fn parse_tools(text: &str) -> Result<BTreeMap<String, Tool>, String> {
    let root: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("tools.json is not valid JSON: {e}"))?;
    let table = root
        .get("tools")
        .and_then(|t| t.as_object())
        .ok_or("tools.json needs a \"tools\" object")?;
    let mut out = BTreeMap::new();
    for (name, v) in table {
        let field = |k: &str| v.get(k).and_then(|x| x.as_str());
        if !safe_word(name) {
            return Err(format!("tools.json: {name:?} is not a usable tool name"));
        }
        let method = match field("method") {
            Some("npm") => Method::Npm,
            Some("brew") => Method::Brew,
            Some("brew-cask") => Method::BrewCask,
            Some("uv-tool") => Method::UvTool,
            other => {
                return Err(format!(
                "tools.json: {name}: method must be npm, brew, brew-cask or uv-tool, got {other:?}"
            ))
            }
        };
        let package = field("package")
            .filter(|p| safe_word(p))
            .ok_or_else(|| format!("tools.json: {name}: needs a plain \"package\""))?
            .to_string();
        let bin = field("bin").unwrap_or(name).to_string();
        if !safe_word(&bin) || bin.contains('/') {
            return Err(format!(
                "tools.json: {name}: \"bin\" must be a plain command name"
            ));
        }
        let check = match v.get("check") {
            None => vec!["--version".to_string()],
            Some(c) => c
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|x| x.as_str().map(str::to_string))
                        .collect::<Option<Vec<_>>>()
                })
                .and_then(|x| x)
                .filter(|a| !a.is_empty())
                .ok_or_else(|| {
                    format!("tools.json: {name}: \"check\" must be a non-empty list of strings")
                })?,
        };
        out.insert(
            name.clone(),
            Tool {
                name: name.clone(),
                method,
                package,
                bin,
                check,
                note: field("note").unwrap_or("").to_string(),
            },
        );
    }
    Ok(out)
}

/// The built-in allowlist.
pub fn load_tools() -> Result<BTreeMap<String, Tool>, String> {
    parse_tools(TOOLS_JSON)
}

// ---------------------------------------------------------------- versions

/// Finds the first version number in a tool's `--version` output.
/// `codex-cli 0.173.0` gives `0.173.0`; `opencode v2.3.2` gives `2.3.2`;
/// `2.1.331 (Claude Code)` gives `2.1.331`.
pub fn extract_version(output: &str) -> Option<String> {
    for tok in output.split_whitespace() {
        let t = tok.trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';' | '"' | '\''));
        let t = t.strip_prefix('v').unwrap_or(t);
        let mut chars = t.chars();
        let ok_start = chars.next().is_some_and(|c| c.is_ascii_digit());
        if ok_start
            && t.contains('.')
            && t.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'))
        {
            return Some(t.trim_end_matches('.').to_string());
        }
    }
    None
}

/// Drops Homebrew's `_1` revision suffix, which `--version` never prints.
fn strip_brew_revision(v: &str) -> &str {
    match v.rsplit_once('_') {
        Some((head, tail)) if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) => head,
        _ => v,
    }
}

fn split_pre(v: &str) -> (&str, Option<&str>) {
    let v = v.split('+').next().unwrap_or(v);
    match v.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (v, None),
    }
}

fn is_numeric(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

/// Compares two numeric strings by value, however long (no overflow).
fn cmp_numeric(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// One identifier of a pre-release: numbers by value, and below words; words as text.
fn cmp_pre_ident(a: &str, b: &str) -> Ordering {
    match (is_numeric(a), is_numeric(b)) {
        (true, true) => cmp_numeric(a, b),
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => a.cmp(b),
    }
}

/// SemVer 2.0.0 section 11: identifiers left to right, and when all the
/// earlier ones are equal the one with more identifiers ranks higher.
fn cmp_prerelease(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.split('.'), b.split('.'));
    loop {
        match (x.next(), y.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(p), Some(q)) => match cmp_pre_ident(p, q) {
                Ordering::Equal => {}
                other => return other,
            },
        }
    }
}

/// The `major.minor.patch` part: numbers by value, and a missing part is 0
/// (`1.2` equals `1.2.0`).
fn cmp_core(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.split('.'), b.split('.'));
    loop {
        let (p, q) = match (x.next(), y.next()) {
            (None, None) => return Ordering::Equal,
            (p, q) => (p.unwrap_or("0"), q.unwrap_or("0")),
        };
        let c = match (is_numeric(p), is_numeric(q)) {
            (true, true) => cmp_numeric(p, q),
            _ => cmp_pre_ident(p, q),
        };
        if c != Ordering::Equal {
            return c;
        }
    }
}

/// Compares two version strings the way semver does: numbers by value
/// (`0.10.0` is newer than `0.9.0`), a leading `v` and build metadata ignored,
/// and a release newer than its own pre-release (`1.0.0` > `1.0.0-rc.1`).
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let a = strip_brew_revision(a.trim().trim_start_matches('v'));
    let b = strip_brew_revision(b.trim().trim_start_matches('v'));
    let (ca, pa) = split_pre(a);
    let (cb, pb) = split_pre(b);
    match cmp_core(ca, cb) {
        Ordering::Equal => {}
        other => return other,
    }
    match (pa, pb) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(p), Some(q)) => cmp_prerelease(p, q),
    }
}

// ---------------------------------------------------------------- running things

/// How a child process ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    Code(i32),
    Signal,
    TimedOut,
    NotStarted(String),
}

/// What a child process printed.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub ended: Ended,
    pub stdout: String,
    pub stderr: String,
}

impl Outcome {
    fn ok(&self) -> bool {
        self.ended == Ended::Code(0)
    }

    /// The most useful text to show for a failure.
    fn detail(&self) -> String {
        let err = self.stderr.trim();
        let out = self.stdout.trim();
        let text = match (err.is_empty(), out.is_empty()) {
            (false, false) => format!("{err}\n{out}"),
            (false, true) => err.to_string(),
            (true, false) => out.to_string(),
            (true, true) => String::new(),
        };
        match &self.ended {
            Ended::NotStarted(e) => format!("could not start: {e}"),
            Ended::TimedOut if text.is_empty() => "timed out".to_string(),
            Ended::Signal if text.is_empty() => "killed by a signal".to_string(),
            Ended::Code(c) if text.is_empty() => format!("exited {c} with no output"),
            _ => text,
        }
    }
}

fn prepend_path(dir: &Path) -> std::ffi::OsString {
    let mut paths = vec![dir.to_path_buf()];
    if let Some(p) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&p));
    }
    std::env::join_paths(paths).unwrap_or_default()
}

fn read_all<R: Read + Send + 'static>(mut r: R) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = r.read_to_end(&mut buf);
        let _ = tx.send(String::from_utf8_lossy(&buf).into_owned());
    });
    rx
}

fn run_capture(
    program: &Path,
    args: &[String],
    path_first: Option<&Path>,
    cwd: &Path,
    timeout: Duration,
) -> Outcome {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if cwd.is_dir() {
        cmd.current_dir(cwd);
    }
    if let Some(dir) = path_first {
        cmd.env("PATH", prepend_path(dir));
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Outcome {
                ended: Ended::NotStarted(e.to_string()),
                stdout: String::new(),
                stderr: String::new(),
            }
        }
    };
    let out_rx = child.stdout.take().map(read_all);
    let err_rx = child.stderr.take().map(read_all);
    let start = Instant::now();
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                break match status.code() {
                    Some(c) => Ended::Code(c),
                    None => Ended::Signal,
                }
            }
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break Ended::TimedOut;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => break Ended::NotStarted(e.to_string()),
        }
    };
    let grab = |rx: Option<mpsc::Receiver<String>>| {
        rx.and_then(|r| r.recv_timeout(Duration::from_secs(2)).ok())
            .unwrap_or_default()
    };
    Outcome {
        ended,
        stdout: grab(out_rx),
        stderr: grab(err_rx),
    }
}

// ---------------------------------------------------------------- environment

/// What the tool needs to know about the machine. Tests build their own.
#[derive(Clone, Debug)]
pub struct Env {
    /// The directories on PATH, in order.
    pub path_dirs: Vec<PathBuf>,
    /// Where child processes run, so a repo `.npmrc` never changes an install.
    pub home: PathBuf,
    /// How long a version check or registry query may take.
    pub timeout: Duration,
}

impl Env {
    pub fn from_process() -> Env {
        let path_dirs = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        Env {
            path_dirs,
            home: std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/")),
            timeout: Duration::from_secs(30),
        }
    }

    fn find_all(&self, bin: &str) -> Vec<PathBuf> {
        let mut seen = Vec::new();
        for dir in &self.path_dirs {
            if dir.as_os_str().is_empty() {
                continue;
            }
            let cand = dir.join(bin);
            let is_exec = std::fs::metadata(&cand)
                .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false);
            if is_exec && !seen.contains(&cand) {
                seen.push(cand);
            }
        }
        seen
    }
}

// ---------------------------------------------------------------- copies

/// Who put a copy where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A global npm install under this prefix (the directory holding `lib/node_modules`).
    Npm(PathBuf),
    BrewFormula,
    BrewCask,
    /// A Python CLI installed by `uv tool` under this environment directory.
    UvTool(PathBuf),
    /// A version-manager shim, which runs whatever the manager has selected.
    Shim,
    Other,
}

impl Origin {
    fn describe(&self) -> String {
        match self {
            Origin::Npm(p) => format!("npm, prefix {}", p.display()),
            Origin::BrewFormula => "Homebrew formula".to_string(),
            Origin::BrewCask => "Homebrew cask".to_string(),
            Origin::UvTool(p) => format!("uv tool, env {}", p.display()),
            Origin::Shim => {
                "version-manager shim: runs whichever copy the manager selects".to_string()
            }
            Origin::Other => "not managed by devtool".to_string(),
        }
    }
}

/// Whether a copy runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Health {
    Works(String),
    /// Does not run: why in one line, then the exact output.
    Broken {
        why: String,
        detail: String,
    },
}

/// One executable on PATH.
#[derive(Clone, Debug)]
pub struct Copy {
    pub path: PathBuf,
    pub real: PathBuf,
    pub origin: Origin,
    pub health: Health,
    /// The version in the npm package's own `package.json`, if there is one.
    pub package_version: Option<String>,
}

fn npm_prefix_of(real: &Path, package: &str) -> Option<PathBuf> {
    let s = real.to_string_lossy();
    let marker = format!("/lib/node_modules/{package}/");
    s.find(&marker).map(|i| PathBuf::from(&s[..i]))
}

fn uv_tool_dir_of(real: &Path, package: &str) -> Option<PathBuf> {
    let s = real.to_string_lossy();
    let lower = package.to_ascii_lowercase();
    let hyphen = lower.replace('_', "-");
    let under = lower.replace('-', "_");
    for candidate in [package, hyphen.as_str(), under.as_str()] {
        let marker = format!("/uv/tools/{candidate}/");
        if let Some(i) = s.find(&marker) {
            return Some(PathBuf::from(&s[..i + marker.len() - 1]));
        }
    }
    None
}

fn classify(tool: &Tool, path: &Path, real: &Path) -> Origin {
    let s = real.to_string_lossy();
    if let Some(prefix) = npm_prefix_of(real, &tool.package) {
        Origin::Npm(prefix)
    } else if path.to_string_lossy().contains("/mise/shims/")
        || real.file_name().is_some_and(|n| n == "mise")
    {
        // Checked before Homebrew: mise itself is usually a Homebrew formula.
        Origin::Shim
    } else if let Some(env_dir) = uv_tool_dir_of(real, &tool.package) {
        Origin::UvTool(env_dir)
    } else if s.contains("/Cellar/") {
        Origin::BrewFormula
    } else if s.contains("/Caskroom/") {
        Origin::BrewCask
    } else {
        Origin::Other
    }
}

fn package_version(prefix: &Path, package: &str) -> Option<String> {
    let text = std::fs::read_to_string(
        prefix
            .join("lib/node_modules")
            .join(package)
            .join("package.json"),
    )
    .ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v.get("version")?.as_str().map(str::to_string)
}

fn probe(env: &Env, tool: &Tool, path: &Path) -> Health {
    let o = run_capture(path, &tool.check, None, &env.home, env.timeout);
    if o.ok() {
        let text = format!("{}\n{}", o.stdout, o.stderr);
        match extract_version(&text) {
            Some(v) => Health::Works(v),
            None => Health::Broken {
                why: "ran, but printed no version number".to_string(),
                detail: o.detail(),
            },
        }
    } else {
        let why = match &o.ended {
            Ended::Code(c) => format!("exited {c}"),
            Ended::Signal => "killed by a signal".to_string(),
            Ended::TimedOut => format!("timed out after {}s", env.timeout.as_secs()),
            Ended::NotStarted(_) => "could not start".to_string(),
        };
        Health::Broken {
            why,
            detail: o.detail(),
        }
    }
}

/// Every copy of the tool on PATH, in PATH order. The first one is the one that runs.
pub fn scan_copies(env: &Env, tool: &Tool) -> Vec<Copy> {
    let mut copies: Vec<Copy> = Vec::new();
    let mut uv_installed_version: Option<Option<String>> = None;
    for path in env.find_all(&tool.bin) {
        let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        // PATH often lists a directory twice, or two directories that link to one file.
        if copies
            .iter()
            .any(|c| c.real == real && c.origin != Origin::Shim)
        {
            continue;
        }
        let origin = classify(tool, &path, &real);
        let package_version = match &origin {
            Origin::Npm(prefix) => package_version(prefix, &tool.package),
            Origin::UvTool(_) => uv_installed_version
                .get_or_insert_with(|| {
                    env.find_all("uv")
                        .into_iter()
                        .next()
                        .and_then(|uv| uv_tool_list(env, &uv).ok())
                        .and_then(|list| list.get(&normalize_py_pkg(&tool.package)).cloned())
                        .map(|e| e.version)
                })
                .clone(),
            _ => None,
        };
        let health = probe(env, tool, &path);
        copies.push(Copy {
            path,
            real,
            origin,
            health,
            package_version,
        });
    }
    copies
}

// ---------------------------------------------------------------- latest version

fn first_json_line(text: &str) -> &str {
    text.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
}

fn npm_latest(env: &Env, npm: &Path, tool: &Tool) -> Result<String, String> {
    let args = vec![
        "view".to_string(),
        tool.package.clone(),
        "version".to_string(),
    ];
    let o = run_capture(npm, &args, npm.parent(), &env.home, env.timeout);
    if !o.ok() {
        return Err(format!(
            "`{} view {} version` failed: {}",
            npm.display(),
            tool.package,
            o.detail()
        ));
    }
    let v = first_json_line(&o.stdout).to_string();
    extract_version(&v).ok_or_else(|| {
        format!(
            "npm answered {v:?} for the latest version of {}",
            tool.package
        )
    })
}

/// What Homebrew knows: the latest version and what it has installed.
pub struct BrewInfo {
    pub latest: String,
    pub installed: Option<String>,
}

/// Reads `brew info --json=v2` output for one formula or cask.
pub fn parse_brew_info(json: &str, cask: bool) -> Result<BrewInfo, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("brew info did not return JSON: {e}"))?;
    if cask {
        let c = v
            .get("casks")
            .and_then(|c| c.get(0))
            .ok_or("brew info lists no such cask")?;
        let latest = c
            .get("version")
            .and_then(|x| x.as_str())
            .ok_or("brew info gives the cask no version")?;
        let installed = c
            .get("installed")
            .and_then(|x| x.as_str())
            .map(str::to_string);
        Ok(BrewInfo {
            latest: strip_brew_revision(latest.split(',').next().unwrap_or(latest)).to_string(),
            installed,
        })
    } else {
        let f = v
            .get("formulae")
            .and_then(|c| c.get(0))
            .ok_or("brew info lists no such formula")?;
        let latest = f
            .get("versions")
            .and_then(|x| x.get("stable"))
            .and_then(|x| x.as_str())
            .ok_or("brew info gives the formula no stable version")?;
        let installed = f
            .get("installed")
            .and_then(|x| x.as_array())
            .and_then(|a| a.last())
            .and_then(|x| x.get("version"))
            .and_then(|x| x.as_str())
            .map(|s| strip_brew_revision(s).to_string());
        Ok(BrewInfo {
            latest: strip_brew_revision(latest).to_string(),
            installed,
        })
    }
}

fn brew_info(env: &Env, brew: &Path, tool: &Tool) -> Result<BrewInfo, String> {
    let cask = tool.method == Method::BrewCask;
    let mut args = vec!["info".to_string(), "--json=v2".to_string()];
    if cask {
        args.push("--cask".to_string());
    }
    args.push(tool.package.clone());
    let o = run_capture(brew, &args, None, &env.home, env.timeout);
    if !o.ok() {
        return Err(format!(
            "`brew info {}` failed: {}",
            tool.package,
            o.detail()
        ));
    }
    parse_brew_info(&o.stdout, cask)
}

/// One tool entry parsed from `uv tool list [--show-paths]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UvToolEntry {
    pub package: String,
    pub version: String,
    pub env_dir: Option<PathBuf>,
    pub bins: BTreeMap<String, Option<PathBuf>>,
}

fn normalize_py_pkg(name: &str) -> String {
    name.to_ascii_lowercase().replace('_', "-")
}

fn split_uv_paren(s: &str) -> (&str, Option<PathBuf>) {
    if let Some(rest) = s.strip_suffix(')') {
        if let Some((head, path)) = rest.rsplit_once(" (") {
            return (head.trim(), Some(PathBuf::from(path)));
        }
    }
    (s, None)
}

/// Parses `uv tool list [--show-paths]` output, keyed by normalized package name.
pub fn parse_uv_tool_list(output: &str) -> BTreeMap<String, UvToolEntry> {
    let mut out: BTreeMap<String, UvToolEntry> = BTreeMap::new();
    let mut current_key: Option<String> = None;
    for raw in output.lines() {
        let line = raw.trim_end();
        if line.trim().is_empty() || line.trim() == "No tools installed" {
            continue;
        }
        if let Some(rest) = line.strip_prefix("- ") {
            if let Some(key) = &current_key {
                let (bin_name, bin_path) = split_uv_paren(rest.trim());
                if let Some(entry) = out.get_mut(key) {
                    entry.bins.insert(bin_name.to_string(), bin_path);
                }
            }
            continue;
        }
        let (head, env_dir) = split_uv_paren(line.trim());
        let mut parts = head.split_whitespace();
        if let (Some(pkg), Some(ver_raw)) = (parts.next(), parts.next()) {
            let version = ver_raw.trim_start_matches('v').to_string();
            let key = normalize_py_pkg(pkg);
            out.insert(
                key.clone(),
                UvToolEntry {
                    package: pkg.to_string(),
                    version,
                    env_dir,
                    bins: BTreeMap::new(),
                },
            );
            current_key = Some(key);
        } else {
            current_key = None;
        }
    }
    out
}

fn uv_tool_list(env: &Env, uv: &Path) -> Result<BTreeMap<String, UvToolEntry>, String> {
    let args = vec![
        "tool".to_string(),
        "list".to_string(),
        "--show-paths".to_string(),
    ];
    let o = run_capture(uv, &args, None, &env.home, env.timeout);
    if !o.ok() {
        return Err(format!("`uv tool list` failed: {}", o.detail()));
    }
    Ok(parse_uv_tool_list(&o.stdout))
}

/// Reads PyPI's `https://pypi.org/pypi/<package>/json` response for the latest version.
pub fn parse_pypi_latest(json: &str) -> Result<String, String> {
    let v: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| format!("PyPI JSON response could not be parsed: {e}"))?;
    let info = v.get("info").ok_or("PyPI JSON has no \"info\" object")?;
    if info.get("yanked").and_then(|x| x.as_bool()) == Some(true) {
        return Err("PyPI marks the latest release as yanked".to_string());
    }
    let ver = info
        .get("version")
        .and_then(|x| x.as_str())
        .ok_or("PyPI JSON gives no info.version")?;
    extract_version(ver).ok_or_else(|| format!("PyPI answered {ver:?} for the latest version"))
}

fn pypi_latest(env: &Env, tool: &Tool) -> Result<String, String> {
    let curl = env
        .find_all("curl")
        .into_iter()
        .next()
        .ok_or_else(|| "no curl on PATH; cannot query PyPI".to_string())?;
    let url = format!("https://pypi.org/pypi/{}/json", tool.package);
    let args = vec!["-fsSL".to_string(), url.clone()];
    let o = run_capture(&curl, &args, None, &env.home, env.timeout);
    if !o.ok() {
        return Err(format!("`curl -fsSL {url}` failed: {}", o.detail()));
    }
    parse_pypi_latest(&o.stdout)
}

// ---------------------------------------------------------------- deciding

/// What a copy needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Works and is at the wanted version.
    Current,
    /// There is no copy.
    Install,
    /// Works, but at the wrong version.
    Upgrade,
    /// Broken, or `--force`: remove and put back.
    Reinstall,
}

/// Does a copy at `have` satisfy `want`? For the latest release, newer is fine
/// (a pre-release channel, say). For a pinned version it must match exactly.
pub fn meets(have: &str, want: &str, pinned: bool) -> bool {
    match compare_versions(have, want) {
        Ordering::Equal => true,
        Ordering::Greater => !pinned,
        Ordering::Less => false,
    }
}

/// Decides what one copy needs.
pub fn decide(health: Option<&Health>, want: &str, pinned: bool, force: bool) -> Action {
    match health {
        None => Action::Install,
        Some(Health::Broken { .. }) => Action::Reinstall,
        Some(Health::Works(_)) if force => Action::Reinstall,
        Some(Health::Works(have)) if meets(have, want, pinned) => Action::Current,
        Some(Health::Works(_)) => Action::Upgrade,
    }
}

// ---------------------------------------------------------------- commands to run

/// One command devtool will run, with the exact words it prints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// A directory put first on PATH for this command (the npm prefix's `bin`,
    /// so npm's own `node` runs it).
    pub path_first: Option<PathBuf>,
}

impl Step {
    /// The command as a person would type it.
    pub fn display(&self) -> String {
        let mut s = String::new();
        if let Some(p) = &self.path_first {
            s.push_str(&format!("PATH={}:$PATH ", p.display()));
        }
        s.push_str(&self.program.display().to_string());
        for a in &self.args {
            s.push(' ');
            s.push_str(a);
        }
        s
    }
}

/// The one npm command that installs, upgrades or repairs a package.
///
/// It installs over the top and never uninstalls first, so a failure cannot
/// leave the user without the tool they had. A reinstall adds `--force`, which
/// makes npm re-fetch the package even when it believes the copy is fine.
fn npm_steps(
    npm: &Path,
    prefix: Option<&Path>,
    package: &str,
    want: &str,
    action: Action,
) -> Vec<Step> {
    let mut args = vec!["install".to_string(), "-g".to_string()];
    if action == Action::Reinstall {
        args.push("--force".to_string());
    }
    if let Some(p) = prefix {
        args.push("--prefix".to_string());
        args.push(p.display().to_string());
    }
    args.push(format!("{package}@{want}"));
    vec![Step {
        program: npm.to_path_buf(),
        args,
        path_first: npm.parent().map(Path::to_path_buf),
    }]
}

fn brew_steps(brew: &Path, tool: &Tool, action: Action, already_installed: bool) -> Vec<Step> {
    let verb = match action {
        Action::Reinstall => "reinstall",
        Action::Upgrade => "upgrade",
        _ if already_installed => "reinstall",
        _ => "install",
    };
    let mut args = vec![verb.to_string()];
    if tool.method == Method::BrewCask {
        args.push("--cask".to_string());
    }
    args.push(tool.package.clone());
    vec![Step {
        program: brew.to_path_buf(),
        args,
        path_first: None,
    }]
}

/// The one `uv tool install` command that installs, upgrades or repairs a Python CLI.
///
/// It never uninstalls first, so a failure cannot leave the user without the
/// tool they had. A broken copy or `--force` adds `--force`; an unpinned
/// upgrade adds `--upgrade`.
fn uv_tool_steps(
    uv: &Path,
    package: &str,
    want: &str,
    pinned: bool,
    action: Action,
    in_uv_list: bool,
) -> Vec<Step> {
    let mut args = vec!["tool".to_string(), "install".to_string()];
    match action {
        Action::Reinstall => {
            args.push("--force".to_string());
            if !pinned {
                args.push("--upgrade".to_string());
            }
        }
        Action::Upgrade => {
            if pinned {
                args.push("--force".to_string());
            } else {
                args.push("--upgrade".to_string());
            }
        }
        Action::Install | Action::Current => {
            if in_uv_list {
                args.push("--force".to_string());
            }
        }
    }
    let spec = if pinned {
        format!("{package}=={want}")
    } else {
        package.to_string()
    };
    args.push(spec);
    vec![Step {
        program: uv.to_path_buf(),
        args,
        path_first: None,
    }]
}

fn run_step(env: &Env, step: &Step) -> Result<(), String> {
    println!("+ {}", step.display());
    let mut cmd = Command::new(&step.program);
    cmd.args(&step.args).stdin(Stdio::null());
    if env.home.is_dir() {
        cmd.current_dir(&env.home);
    }
    if let Some(p) = &step.path_first {
        cmd.env("PATH", prepend_path(p));
    }
    // Output goes straight to the terminal, so an error is shown exactly as the
    // package manager printed it.
    match cmd.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!(
            "`{}` failed ({}); its output is above",
            step.display(),
            s.code()
                .map(|c| format!("exit {c}"))
                .unwrap_or_else(|| "killed by a signal".into())
        )),
        Err(e) => Err(format!("could not run `{}`: {e}", step.display())),
    }
}

// ---------------------------------------------------------------- the commands

/// Parsed command line.
#[derive(Default, Debug)]
pub struct Opts {
    pub dry_run: bool,
    pub force: bool,
    pub all_copies: bool,
    pub all: bool,
    pub version: Option<String>,
}

fn parse_args(args: &[String]) -> Result<(String, Vec<String>, Opts), String> {
    let mut opts = Opts::default();
    let mut words = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--dry-run" => opts.dry_run = true,
            "--force" => opts.force = true,
            "--all-copies" => opts.all_copies = true,
            "--all" => opts.all = true,
            "--version" => {
                let v = it
                    .next()
                    .ok_or("--version needs a value, like --version 1.2.3")?;
                if extract_version(v).as_deref() != Some(v.trim_start_matches('v')) || !safe_word(v)
                {
                    return Err(format!("--version {v:?} is not a version number"));
                }
                opts.version = Some(v.trim_start_matches('v').to_string());
            }
            s if s.starts_with("--version=") => {
                return Err("write --version 1.2.3, with a space".to_string())
            }
            "-h" | "--help" | "help" => words.push("help".to_string()),
            s if s.starts_with('-') => return Err(format!("unknown option {s:?}")),
            s => words.push(s.to_string()),
        }
    }
    if words.is_empty() {
        return Err("no command given".to_string());
    }
    let cmd = words.remove(0);
    Ok((cmd, words, opts))
}

/// Runs the command line `args` (without the program name). Returns the exit code.
pub fn run(args: &[String], env: &Env) -> i32 {
    let (cmd, words, opts) = match parse_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}\n{USAGE}");
            return EXIT_ERROR;
        }
    };
    if cmd == "help" {
        println!("{USAGE}");
        return EXIT_OK;
    }
    let tools = match load_tools() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_ERROR;
        }
    };
    let result = match cmd.as_str() {
        "list" => no_extra(&words, 0, "list").map(|_| cmd_list(&tools)),
        "status" => {
            no_extra(&words, 1, "status").and_then(|_| cmd_status(env, &tools, words.first()))
        }
        "install" => one_name(&words, "install")
            .and_then(|n| lookup(&tools, n).and_then(|t| apply(env, t, &opts, Mode::Install))),
        "upgrade" => upgrade(env, &tools, &words, &opts),
        other => Err(format!("unknown command {other:?}\n{USAGE}")),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            EXIT_ERROR
        }
    }
}

fn no_extra(words: &[String], max: usize, cmd: &str) -> Result<(), String> {
    if words.len() > max {
        Err(format!(
            "`{cmd}` takes {max} name{}, got {}",
            if max == 1 { "" } else { "s" },
            words.len()
        ))
    } else {
        Ok(())
    }
}

fn one_name<'a>(words: &'a [String], cmd: &str) -> Result<&'a str, String> {
    match words {
        [n] => Ok(n),
        [] => Err(format!("`{cmd}` needs a tool name (see `list`)")),
        _ => Err(format!("`{cmd}` takes one tool name at a time")),
    }
}

/// Refuses anything not on the allowlist.
fn lookup<'a>(tools: &'a BTreeMap<String, Tool>, name: &str) -> Result<&'a Tool, String> {
    tools.get(name).ok_or_else(|| {
        format!(
            "{name:?} is not on the allowlist, so devtool will not install it. Known tools: {}.\n\
             To add one, put it in tools/devtool/tools.json (method, package, bin, check) and open a PR; \
             see tools/devtool/README.md.",
            tools.keys().cloned().collect::<Vec<_>>().join(", ")
        )
    })
}

fn cmd_list(tools: &BTreeMap<String, Tool>) -> i32 {
    println!("{:<10} {:<20} {:<22} CHECK", "NAME", "HOW", "PACKAGE");
    for t in tools.values() {
        println!(
            "{:<10} {:<20} {:<22} {} {}",
            t.name,
            t.method.label(),
            t.package,
            t.bin,
            t.check.join(" ")
        );
    }
    EXIT_OK
}

/// The npm to use, and the prefix it installs into.
struct NpmHome {
    npm: PathBuf,
    prefix: Option<PathBuf>,
}

fn npm_in_prefix(prefix: &Path) -> Option<PathBuf> {
    let p = prefix.join("bin/npm");
    p.is_file().then_some(p)
}

/// The npm that owns the copy that runs; failing that, the first npm on PATH.
fn npm_for_runner(env: &Env, copies: &[Copy]) -> Result<(NpmHome, Option<String>), String> {
    if let Some(Copy {
        origin: Origin::Npm(prefix),
        path,
        ..
    }) = copies.first()
    {
        if let Some(npm) = npm_in_prefix(prefix) {
            return Ok((
                NpmHome {
                    npm,
                    prefix: Some(prefix.clone()),
                },
                None,
            ));
        }
        return Err(format!(
            "{} is an npm install under {}, but there is no bin/npm there to repair it with",
            path.display(),
            prefix.display()
        ));
    }
    let npm = env
        .find_all("npm")
        .into_iter()
        .next()
        .ok_or("no npm on PATH; install node first")?;
    let real = std::fs::canonicalize(&npm).unwrap_or_else(|_| npm.clone());
    let prefix = npm_prefix_of(&real, "npm");
    let note = match copies.first() {
        Some(c) => Some(format!(
            "the copy that runs ({}) was not installed by npm; npm will add one under {}",
            c.path.display(),
            prefix
                .as_ref()
                .map_or("npm's default prefix".to_string(), |p| p
                    .display()
                    .to_string())
        )),
        None => None,
    };
    Ok((NpmHome { npm, prefix }, note))
}

fn show_copy_line(c: &Copy, runs: bool, latest: Option<&str>) -> String {
    let mark = if runs { "*" } else { " " };
    let (state, version) = match &c.health {
        Health::Broken { .. } => (
            "BROKEN",
            c.package_version
                .as_ref()
                .map_or("-".to_string(), |v| format!("package {v}")),
        ),
        Health::Works(v) => match latest {
            Some(l) if !meets(v, l, false) => ("OUTDATED", v.clone()),
            _ => ("OK", v.clone()),
        },
    };
    format!(
        "  {mark} {state:<9} {version:<16} {}  ({})",
        c.path.display(),
        c.origin.describe()
    )
}

fn cmd_status(
    env: &Env,
    tools: &BTreeMap<String, Tool>,
    name: Option<&String>,
) -> Result<i32, String> {
    let one = match name {
        Some(n) => Some(lookup(tools, n)?),
        None => None,
    };
    let mut finding = false;
    let list: Vec<&Tool> = match one {
        Some(t) => vec![t],
        None => tools.values().collect(),
    };
    for (i, tool) in list.iter().enumerate() {
        if i > 0 {
            println!();
        }
        finding |= status_one(env, tool, one.is_some());
    }
    Ok(if finding { EXIT_FINDING } else { EXIT_OK })
}

/// Prints one tool's status; returns true if it found something to fix.
fn status_one(env: &Env, tool: &Tool, asked_by_name: bool) -> bool {
    let copies = scan_copies(env, tool);
    let latest: Result<String, String> = match tool.method {
        Method::Npm => {
            npm_for_runner(env, &copies).and_then(|(h, _)| npm_latest(env, &h.npm, tool))
        }
        Method::Brew | Method::BrewCask => env
            .find_all("brew")
            .into_iter()
            .next()
            .ok_or_else(|| "no brew on PATH".to_string())
            .and_then(|b| brew_info(env, &b, tool).map(|i| i.latest)),
        Method::UvTool => env
            .find_all("uv")
            .into_iter()
            .next()
            .ok_or_else(|| "no uv on PATH".to_string())
            .and_then(|_| pypi_latest(env, tool)),
    };
    println!("{}  ({}: {})", tool.name, tool.method.label(), tool.package);
    match &latest {
        Ok(l) => println!("  latest available: {l}"),
        Err(e) => println!(
            "  latest available: unknown ({})",
            e.lines().next().unwrap_or("")
        ),
    }
    let latest_ok = latest.as_ref().ok().map(String::as_str);
    if copies.is_empty() {
        println!("  not installed (no `{}` on PATH)", tool.bin);
        return asked_by_name;
    }
    println!("  copies on PATH, first one runs (*):");
    for (i, c) in copies.iter().enumerate() {
        println!("{}", show_copy_line(c, i == 0, latest_ok));
        if let Health::Broken { why, detail } = &c.health {
            println!("        {}: {}", why, detail.lines().next().unwrap_or(""));
        }
    }
    let mut finding = false;
    let first = &copies[0];
    match &first.health {
        Health::Broken { .. } => {
            println!("  verdict: BROKEN. `{}` on PATH does not run. Fix: bazel run //tools/devtool -- install {}", tool.bin, tool.name);
            finding = true;
        }
        Health::Works(v) => match latest_ok {
            Some(l) if !meets(v, l, false) => {
                println!("  verdict: OUTDATED ({v}, latest {l}). Fix: bazel run //tools/devtool -- upgrade {}", tool.name);
                finding = true;
            }
            _ => println!("  verdict: OK"),
        },
    }
    let extra_broken: Vec<&Copy> = copies
        .iter()
        .skip(1)
        .filter(|c| matches!(c.health, Health::Broken { .. }))
        .collect();
    if !extra_broken.is_empty() {
        println!(
            "  note: {} other cop{} on PATH {} broken. They are left alone; add --all-copies to `install` to repair npm ones.",
            extra_broken.len(),
            if extra_broken.len() == 1 { "y" } else { "ies" },
            if extra_broken.len() == 1 { "is" } else { "are" },
        );
        finding = true;
    }
    finding
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Install,
    Upgrade,
}

fn upgrade(
    env: &Env,
    tools: &BTreeMap<String, Tool>,
    words: &[String],
    opts: &Opts,
) -> Result<i32, String> {
    if opts.all {
        if !words.is_empty() {
            return Err("`upgrade --all` takes no name".to_string());
        }
        if opts.version.is_some() {
            return Err("--version names one version; it cannot go with --all".to_string());
        }
        let (mut failed, mut changed) = (false, false);
        for tool in tools.values() {
            if scan_copies(env, tool).is_empty() {
                println!("{}: not installed, skipped", tool.name);
                continue;
            }
            println!("== {}", tool.name);
            match apply(env, tool, opts, Mode::Upgrade) {
                Ok(EXIT_OK) => changed = true,
                Ok(_) => {}
                Err(e) => {
                    eprintln!("error: {}: {e}", tool.name);
                    failed = true;
                }
            }
        }
        return Ok(if failed {
            EXIT_ERROR
        } else if changed {
            EXIT_OK
        } else {
            EXIT_FINDING
        });
    }
    let name = one_name(words, "upgrade")?;
    let tool = lookup(tools, name)?;
    apply(env, tool, opts, Mode::Upgrade)
}

/// The shared body of `install` and `upgrade`.
fn apply(env: &Env, tool: &Tool, opts: &Opts, mode: Mode) -> Result<i32, String> {
    let copies = scan_copies(env, tool);
    if mode == Mode::Upgrade && copies.is_empty() {
        return Err(format!(
            "{} is not installed. Use `bazel run //tools/devtool -- install {}`.",
            tool.name, tool.name
        ));
    }
    match tool.method {
        Method::Npm => apply_npm(env, tool, opts, &copies),
        Method::Brew | Method::BrewCask => apply_brew(env, tool, opts, &copies),
        Method::UvTool => apply_uv_tool(env, tool, opts, &copies),
    }
}

fn describe_action(a: Action, health: Option<&Health>) -> String {
    match (a, health) {
        (Action::Current, _) => "current and runs".to_string(),
        (Action::Install, _) => "not installed here".to_string(),
        (Action::Upgrade, Some(Health::Works(v))) => format!("runs, but {v} is out of date"),
        (Action::Upgrade, _) => "out of date".to_string(),
        (Action::Reinstall, Some(Health::Broken { why, .. })) => {
            format!("BROKEN ({why}), will be reinstalled")
        }
        (Action::Reinstall, _) => "will be reinstalled (--force)".to_string(),
    }
}

fn apply_npm(env: &Env, tool: &Tool, opts: &Opts, copies: &[Copy]) -> Result<i32, String> {
    let (home, note) = npm_for_runner(env, copies)?;
    if let Some(n) = note {
        println!("note: {n}");
    }
    let pinned = opts.version.is_some();
    let want = match &opts.version {
        Some(v) => v.clone(),
        None => npm_latest(env, &home.npm, tool)?,
    };
    println!(
        "{}: {} {}, using {}",
        tool.name,
        if pinned { "pinned to" } else { "latest is" },
        want,
        home.npm.display()
    );

    // The copy that runs comes first; the others only when asked.
    struct Target {
        npm: PathBuf,
        prefix: Option<PathBuf>,
        copy: Option<Copy>,
    }
    let mut targets = vec![Target {
        npm: home.npm.clone(),
        prefix: home.prefix.clone(),
        copy: match (&home.prefix, copies.first()) {
            (Some(p), Some(c)) if c.origin == Origin::Npm(p.clone()) => Some(c.clone()),
            _ => None,
        },
    }];
    for c in copies.iter().skip(1) {
        match &c.origin {
            Origin::Npm(p) if targets.iter().all(|t| t.prefix.as_ref() != Some(p)) => {
                if !opts.all_copies {
                    println!(
                        "other copy, left alone: {} ({}){}",
                        c.path.display(),
                        c.origin.describe(),
                        if matches!(c.health, Health::Broken { .. }) {
                            " is BROKEN; add --all-copies to repair it"
                        } else {
                            ""
                        }
                    );
                    continue;
                }
                match npm_in_prefix(p) {
                    Some(npm) => targets.push(Target {
                        npm,
                        prefix: Some(p.clone()),
                        copy: Some(c.clone()),
                    }),
                    None => println!(
                        "other copy, cannot repair: {} has no bin/npm under {}",
                        c.path.display(),
                        p.display()
                    ),
                }
            }
            Origin::Npm(_) => {}
            _ => println!(
                "other copy, left alone: {} ({}){}",
                c.path.display(),
                c.origin.describe(),
                if matches!(c.health, Health::Broken { .. }) {
                    " is BROKEN"
                } else {
                    ""
                }
            ),
        }
    }

    let mut planned: Vec<(usize, Action, Vec<Step>)> = Vec::new();
    for (i, t) in targets.iter().enumerate() {
        let action = decide(
            t.copy.as_ref().map(|c| &c.health),
            &want,
            pinned,
            opts.force,
        );
        let place = t
            .prefix
            .as_ref()
            .map_or("npm's default prefix".to_string(), |p| {
                p.display().to_string()
            });
        println!(
            "  {place}: {}",
            describe_action(action, t.copy.as_ref().map(|c| &c.health))
        );
        if action != Action::Current {
            planned.push((
                i,
                action,
                npm_steps(&t.npm, t.prefix.as_deref(), &tool.package, &want, action),
            ));
        }
    }
    if planned.is_empty() {
        println!(
            "{} {} is current and runs. Nothing to do (--force reinstalls).",
            tool.name, want
        );
        return Ok(EXIT_FINDING);
    }
    if opts.dry_run {
        for (_, _, steps) in &planned {
            for s in steps {
                println!("+ {}   (dry run, not run)", s.display());
            }
        }
        println!("dry run: nothing was changed.");
        return Ok(EXIT_OK);
    }
    for (_, _, steps) in &planned {
        for s in steps {
            run_step(env, s).map_err(|e| {
                format!(
                    "{e}\ndevtool installs over the existing copy and never uninstalls first, so nothing was uninstalled. \
                     See what is there now with: bazel run //tools/devtool -- status {}",
                    tool.name
                )
            })?;
        }
    }

    // Verify: each place we touched must run at the wanted version, and so must
    // whatever `bin` now resolves to on PATH.
    for (i, _, _) in &planned {
        let t = &targets[*i];
        if let Some(p) = &t.prefix {
            let bin = p.join("bin").join(&tool.bin);
            verify(env, tool, &bin, &want, pinned)?;
        }
    }
    verify_first_on_path(env, tool, &want, pinned, None)
}

fn verify(env: &Env, tool: &Tool, bin: &Path, want: &str, pinned: bool) -> Result<(), String> {
    match probe(env, tool, bin) {
        Health::Works(v) if meets(&v, want, pinned) => Ok(()),
        Health::Works(v) => Err(format!(
            "installed, but {} reports {v}, not {want}",
            bin.display()
        )),
        Health::Broken { why, detail } => Err(format!(
            "installed, but `{} {}` still fails ({why}):\n{detail}",
            bin.display(),
            tool.check.join(" ")
        )),
    }
}

fn verify_first_on_path(
    env: &Env,
    tool: &Tool,
    want: &str,
    pinned: bool,
    missing_hint: Option<&str>,
) -> Result<i32, String> {
    let after = scan_copies(env, tool);
    let first = after.first().ok_or_else(|| match missing_hint {
        Some(h) => format!("installed, but `{}` is still not on PATH ({h})", tool.bin),
        None => format!("installed, but `{}` is still not on PATH", tool.bin),
    })?;
    match &first.health {
        Health::Works(v) if meets(v, want, pinned) => {
            println!("ok: {} {} runs from {}", tool.name, v, first.path.display());
            Ok(EXIT_OK)
        }
        Health::Works(v) => Err(format!(
            "installed {want}, but `{}` on PATH is {} and still runs {v}. A different copy comes first on PATH.",
            tool.bin,
            first.path.display()
        )),
        Health::Broken { why, detail } => Err(format!(
            "installed, but `{}` ({}) still does not run: {why}\n{detail}",
            first.path.display(),
            tool.check.join(" ")
        )),
    }
}

fn apply_brew(env: &Env, tool: &Tool, opts: &Opts, copies: &[Copy]) -> Result<i32, String> {
    if opts.version.is_some() {
        return Err(format!(
            "Homebrew cannot install an exact version of {}. Use a versioned formula (for example node@22) by adding it to tools.json.",
            tool.package
        ));
    }
    let brew = env
        .find_all("brew")
        .into_iter()
        .next()
        .ok_or("no brew on PATH; install Homebrew first")?;
    let info = brew_info(env, &brew, tool)?;
    let want = info.latest.clone();
    println!(
        "{}: latest is {} (as of Homebrew's last update), using {}",
        tool.name,
        want,
        brew.display()
    );
    if let Some(c) = copies.first() {
        let want_origin = if tool.method == Method::BrewCask {
            Origin::BrewCask
        } else {
            Origin::BrewFormula
        };
        if c.origin != want_origin {
            println!(
                "note: the copy that runs ({}) was not installed by Homebrew, so Homebrew's copy may not be the one that runs",
                c.path.display()
            );
        }
    }
    for c in copies.iter().skip(1) {
        println!(
            "other copy, left alone: {} ({}){}",
            c.path.display(),
            c.origin.describe(),
            if matches!(c.health, Health::Broken { .. }) {
                " is BROKEN"
            } else {
                ""
            }
        );
    }
    let action = decide(copies.first().map(|c| &c.health), &want, false, opts.force);
    println!(
        "  {}",
        describe_action(action, copies.first().map(|c| &c.health))
    );
    if action == Action::Current {
        println!(
            "{} {} is current and runs. Nothing to do (--force reinstalls).",
            tool.name, want
        );
        return Ok(EXIT_FINDING);
    }
    let steps = brew_steps(&brew, tool, action, info.installed.is_some());
    if opts.dry_run {
        for s in &steps {
            println!("+ {}   (dry run, not run)", s.display());
        }
        println!("dry run: nothing was changed.");
        return Ok(EXIT_OK);
    }
    for s in &steps {
        run_step(env, s).map_err(|e| {
            format!(
                "{e}\nSee what is installed now with: bazel run //tools/devtool -- status {}",
                tool.name
            )
        })?;
    }
    verify_first_on_path(env, tool, &want, false, None)
}

fn apply_uv_tool(env: &Env, tool: &Tool, opts: &Opts, copies: &[Copy]) -> Result<i32, String> {
    let uv = env
        .find_all("uv")
        .into_iter()
        .next()
        .ok_or("no uv on PATH; install uv first")?;
    let uv_list = uv_tool_list(env, &uv).unwrap_or_default();
    let in_uv_list = uv_list.contains_key(&normalize_py_pkg(&tool.package));

    let pinned = opts.version.is_some();
    let want = match &opts.version {
        Some(v) => v.clone(),
        None => pypi_latest(env, tool)?,
    };
    println!(
        "{}: {} {}, using {}",
        tool.name,
        if pinned { "pinned to" } else { "latest is" },
        want,
        uv.display()
    );
    if let Some(c) = copies.first() {
        if !matches!(c.origin, Origin::UvTool(_)) {
            println!(
                "note: the copy that runs ({}) was not installed by uv tool, so uv's copy may not be the one that runs",
                c.path.display()
            );
        }
    }
    for c in copies.iter().skip(1) {
        println!(
            "other copy, left alone: {} ({}){}",
            c.path.display(),
            c.origin.describe(),
            if matches!(c.health, Health::Broken { .. }) {
                " is BROKEN"
            } else {
                ""
            }
        );
    }

    let action = decide(copies.first().map(|c| &c.health), &want, pinned, opts.force);
    println!(
        "  {}",
        describe_action(action, copies.first().map(|c| &c.health))
    );
    if action == Action::Current {
        println!(
            "{} {} is current and runs. Nothing to do (--force reinstalls).",
            tool.name, want
        );
        return Ok(EXIT_FINDING);
    }

    let steps = uv_tool_steps(&uv, &tool.package, &want, pinned, action, in_uv_list);
    if opts.dry_run {
        for s in &steps {
            println!("+ {}   (dry run, not run)", s.display());
        }
        println!("dry run: nothing was changed.");
        return Ok(EXIT_OK);
    }
    for s in &steps {
        run_step(env, s).map_err(|e| {
            format!(
                "{e}\ndevtool installs over the existing copy and never uninstalls first, so nothing was uninstalled. \
                 See what is there now with: bazel run //tools/devtool -- status {}",
                tool.name
            )
        })?;
    }

    if let Ok(after_list) = uv_tool_list(env, &uv) {
        if let Some(entry) = after_list.get(&normalize_py_pkg(&tool.package)) {
            if let Some(Some(bin_path)) = entry.bins.get(&tool.bin) {
                if bin_path.exists() {
                    verify(env, tool, bin_path, &want, pinned)?;
                }
            }
        }
    }
    verify_first_on_path(
        env,
        tool,
        &want,
        pinned,
        Some("add uv's tool bin directory, e.g. ~/.local/bin, to PATH"),
    )
}
