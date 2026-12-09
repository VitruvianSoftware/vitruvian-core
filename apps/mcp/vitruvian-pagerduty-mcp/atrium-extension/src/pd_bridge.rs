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

//! The bridge to `pdctl`, the PagerDuty command line this extension is a
//! face of. Everything goes through `std::process::Command` with an argv
//! array: no shell, so nothing an incident says (a title, a service name)
//! can ever become a command. Incident ids are checked before they are
//! passed, so an id can never look like a flag.
//!
//! The process itself sits behind [`PdRunner`], so the logic above it is
//! tested offline with a recorded runner.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

/// How long a read (`doctor`, `snapshot`) may take.
const READ_TIMEOUT: Duration = Duration::from_secs(20);
/// How long a write (`action ...`) may take.
const ACTION_TIMEOUT: Duration = Duration::from_secs(40);
/// The most output kept from one run.
const OUTPUT_LIMIT: u64 = 2 * 1024 * 1024;
/// The most characters of a failure's words kept: they may reach a panel.
const MESSAGE_LIMIT: usize = 240;

/// What can go wrong between the extension and `pdctl`.
#[derive(Clone, Debug, PartialEq)]
pub enum BridgeError {
    /// No `pdctl` was found, or it could not be started.
    NotFound,
    /// It started and then failed to run.
    Spawn(String),
    /// It took too long and was stopped.
    Timeout,
    /// It ran and exited with a failure: the code and its words.
    Failed { code: i32, message: String },
    /// It answered, but not with JSON this extension reads.
    BadJson(String),
    /// An incident id that is not safe to pass on.
    BadId,
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BridgeError::NotFound => f.write_str("pdctl was not found"),
            BridgeError::Spawn(why) => write!(f, "pdctl could not run: {why}"),
            BridgeError::Timeout => f.write_str("pdctl took too long"),
            BridgeError::Failed { code, message } if message.is_empty() => {
                write!(f, "pdctl failed (exit {code})")
            }
            BridgeError::Failed { message, .. } => f.write_str(message),
            BridgeError::BadJson(why) => write!(f, "pdctl gave unreadable JSON: {why}"),
            BridgeError::BadId => f.write_str("that is not a PagerDuty incident id"),
        }
    }
}

/// What one run of `pdctl` left behind.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Runs `pdctl`. The real one starts a process; a test's returns what it
/// was given.
pub trait PdRunner {
    /// Runs `pdctl` with these arguments to its end, and returns what it
    /// printed. `timeout` bounds the run.
    fn run(&self, args: &[&str], timeout: Duration) -> Result<RunOutput, BridgeError>;

    /// Starts `pdctl` with these arguments and leaves it running. `Ok(true)`
    /// when it was started, `Ok(false)` when an earlier one still runs.
    fn spawn_detached(&self, args: &[&str]) -> Result<bool, BridgeError>;
}

/// Where `pdctl` is looked for, in the order that decides which one runs.
#[derive(Clone, Debug, Default)]
pub struct Locator {
    /// `--pdctl <path>` on the tool's own command line.
    pub explicit: Option<PathBuf>,
    /// `PDCTL_BIN`.
    pub env_bin: Option<PathBuf>,
    /// The person's home folder.
    pub home: Option<PathBuf>,
    /// `PATH`.
    pub path: Option<OsString>,
}

impl Locator {
    /// What the process was started with: `args` without the program's name.
    pub fn from_environment(args: &[String]) -> Locator {
        Locator {
            explicit: explicit_from_args(args),
            env_bin: std::env::var_os("PDCTL_BIN")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            home: std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            path: std::env::var_os("PATH"),
        }
    }

    /// The places to look, in order: `--pdctl`, `PDCTL_BIN`,
    /// `~/.local/bin/pdctl`, `/opt/homebrew/bin/pdctl`, `/usr/local/bin/pdctl`,
    /// then each folder of `PATH`.
    pub fn candidates(&self) -> Vec<PathBuf> {
        let mut found = Vec::new();
        found.extend(self.explicit.clone());
        found.extend(self.env_bin.clone());
        if let Some(home) = &self.home {
            found.push(home.join(".local/bin/pdctl"));
        }
        found.push(PathBuf::from("/opt/homebrew/bin/pdctl"));
        found.push(PathBuf::from("/usr/local/bin/pdctl"));
        if let Some(path) = &self.path {
            for folder in std::env::split_paths(path) {
                if !folder.as_os_str().is_empty() {
                    found.push(folder.join("pdctl"));
                }
            }
        }
        found
    }

    /// The first candidate `usable` accepts.
    pub fn resolve(&self, usable: impl Fn(&Path) -> bool) -> Option<PathBuf> {
        self.candidates().into_iter().find(|p| usable(p))
    }
}

/// `--pdctl <path>` or `--pdctl=<path>`.
pub fn explicit_from_args(args: &[String]) -> Option<PathBuf> {
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "--pdctl" {
            return it.next().filter(|v| !v.is_empty()).map(PathBuf::from);
        }
        if let Some(value) = arg.strip_prefix("--pdctl=") {
            if !value.is_empty() {
                return Some(PathBuf::from(value));
            }
        }
    }
    None
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

struct RunningDashboard {
    child: Child,
    url: Option<String>,
}

fn extract_loopback_url(line: &str) -> Option<String> {
    for tok in line.split_whitespace() {
        let trimmed = tok.trim_end_matches('/');
        if let Some(port_str) = trimmed.strip_prefix("http://127.0.0.1:") {
            if !port_str.is_empty() && port_str.chars().all(|c| c.is_ascii_digit()) {
                if port_str.parse::<u16>().is_ok_and(|p| p > 0) {
                    return Some(format!("{trimmed}/"));
                }
            }
        }
    }
    None
}

fn read_saved_dashboard_url() -> Option<String> {
    let home = std::env::var_os("PAGERDUTY_MCP_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|h| PathBuf::from(h).join(".config/vitruvian/pagerduty-mcp"))
        })?;
    let text = std::fs::read_to_string(home.join("dashboard.url")).ok()?;
    extract_loopback_url(&text)
}

fn open_browser(url: &str) {
    if !url.starts_with("http://127.0.0.1:") {
        return;
    }
    let res = if cfg!(target_os = "macos") {
        Command::new("open")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    } else if cfg!(target_os = "windows") {
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    } else {
        Command::new("xdg-open")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    };
    drop(res);
}

/// The runner that starts the real `pdctl`.
pub struct ProcessRunner {
    locator: Locator,
    dashboard: Mutex<Option<RunningDashboard>>,
}

impl ProcessRunner {
    pub fn new(locator: Locator) -> ProcessRunner {
        ProcessRunner {
            locator,
            dashboard: Mutex::new(None),
        }
    }

    /// Where `pdctl` is, if anywhere.
    pub fn binary(&self) -> Option<PathBuf> {
        self.locator.resolve(is_executable)
    }
}

impl PdRunner for ProcessRunner {
    fn run(&self, args: &[&str], timeout: Duration) -> Result<RunOutput, BridgeError> {
        let bin = self.binary().ok_or(BridgeError::NotFound)?;
        let mut child = Command::new(&bin)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => BridgeError::NotFound,
                _ => BridgeError::Spawn(e.to_string()),
            })?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let out = thread::spawn(move || read_capped(stdout));
        let err = thread::spawn(move || read_capped(stderr));
        let deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(BridgeError::Timeout);
                }
                Ok(None) => thread::sleep(Duration::from_millis(15)),
                Err(e) => return Err(BridgeError::Spawn(e.to_string())),
            }
        };
        Ok(RunOutput {
            code: status.code().unwrap_or(-1),
            stdout: out.join().unwrap_or_default(),
            stderr: err.join().unwrap_or_default(),
        })
    }

    fn spawn_detached(&self, args: &[&str]) -> Result<bool, BridgeError> {
        let mut held = self.dashboard.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(running) = held.as_mut() {
            if matches!(running.child.try_wait(), Ok(None)) {
                let url = running.url.clone().or_else(read_saved_dashboard_url);
                if let Some(ref u) = url {
                    open_browser(u);
                    running.url = Some(u.clone());
                }
                return Ok(false);
            }
        }
        let bin = self.binary().ok_or(BridgeError::NotFound)?;
        let mut child = Command::new(&bin)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| BridgeError::Spawn(e.to_string()))?;
        let url = if let Some(stdout) = child.stdout.take() {
            let (tx, rx) = mpsc::channel();
            thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok() {
                    let _ = tx.send(extract_loopback_url(&line));
                }
                let _ = std::io::copy(&mut reader, &mut std::io::sink());
            });
            rx.recv_timeout(Duration::from_secs(2))
                .ok()
                .flatten()
                .or_else(read_saved_dashboard_url)
        } else {
            read_saved_dashboard_url()
        };
        *held = Some(RunningDashboard { child, url });
        Ok(true)
    }
}

fn read_capped(pipe: Option<impl Read>) -> String {
    let mut bytes = Vec::new();
    if let Some(pipe) = pipe {
        let _ = pipe.take(OUTPUT_LIMIT).read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// What the person can do to an incident.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Ack,
    /// Snooze, in whole seconds.
    Snooze(u64),
    Resolve,
}

impl Action {
    /// The one hour the Snooze button means.
    pub const SNOOZE_ONE_HOUR: Action = Action::Snooze(3600);

    /// What the action is called in words: "Acknowledged".
    pub fn done_word(&self) -> &'static str {
        match self {
            Action::Ack => "Acknowledged",
            Action::Snooze(_) => "Snoozed",
            Action::Resolve => "Resolved",
        }
    }
}

/// `pdctl`'s duration words: `1h`, `30m`, or seconds as `90s`.
fn duration_word(seconds: u64) -> String {
    if seconds >= 3600 && seconds % 3600 == 0 {
        format!("{}h", seconds / 3600)
    } else if seconds >= 60 && seconds % 60 == 0 {
        format!("{}m", seconds / 60)
    } else {
        format!("{seconds}s")
    }
}

/// An id PagerDuty could have made: letters, digits, `_` and `-`, not
/// starting with `-`, and short. Anything else is never passed on.
pub fn valid_incident_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A failure's words, one line, short, and without control characters.
fn tidy(words: &str) -> String {
    let one_line: String = words
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    if one_line.chars().count() > MESSAGE_LIMIT {
        let cut: String = one_line.chars().take(MESSAGE_LIMIT).collect();
        format!("{cut}...")
    } else {
        one_line
    }
}

/// The words in a JSON error answer, if it has any: `error`, `message`.
fn words_of(stdout: &str) -> Option<String> {
    let value: Value = serde_json::from_str(stdout.trim()).ok()?;
    for key in ["error", "message"] {
        match value.get(key) {
            Some(Value::String(s)) if !s.is_empty() => return Some(s.clone()),
            Some(Value::Object(o)) => {
                if let Some(Value::String(s)) = o.get("message") {
                    return Some(s.clone());
                }
            }
            _ => {}
        }
    }
    None
}

/// The extension's view of `pdctl`.
pub struct PdBridge<R: PdRunner> {
    runner: R,
}

impl<R: PdRunner> PdBridge<R> {
    pub fn new(runner: R) -> PdBridge<R> {
        PdBridge { runner }
    }

    /// `pdctl doctor --json`.
    pub fn doctor(&self) -> Result<Doctor, BridgeError> {
        let value = self.json(&["doctor", "--json"], READ_TIMEOUT, true)?;
        Ok(Doctor::from_json(&value))
    }

    /// `pdctl snapshot --json`.
    pub fn snapshot(&self) -> Result<Snapshot, BridgeError> {
        let value = self.json(&["snapshot", "--json"], READ_TIMEOUT, false)?;
        Ok(Snapshot::from_json(&value))
    }

    /// `pdctl action <ack|snooze|resolve> <id> ... --json`. The words of
    /// what happened.
    pub fn action(&self, action: &Action, id: &str) -> Result<String, BridgeError> {
        if !valid_incident_id(id) {
            return Err(BridgeError::BadId);
        }
        let duration;
        let args: Vec<&str> = match action {
            Action::Ack => vec!["action", "ack", id, "--json"],
            // The panel asked twice before it got here: `pdctl` wants that said.
            Action::Resolve => vec!["action", "resolve", id, "--confirm", "--json"],
            Action::Snooze(seconds) => {
                duration = duration_word(*seconds);
                vec!["action", "snooze", id, "--duration", &duration, "--json"]
            }
        };
        let out = self.runner.run(&args, ACTION_TIMEOUT)?;
        if out.code != 0 {
            return Err(failure(&out));
        }
        // Success is the exit status. An answer that says `ok: false` anyway
        // is believed.
        if let Ok(value) = serde_json::from_str::<Value>(out.stdout.trim()) {
            if value.get("ok").and_then(Value::as_bool) == Some(false) {
                let message = words_of(&out.stdout).unwrap_or_default();
                return Err(BridgeError::Failed {
                    code: 0,
                    message: tidy(&message),
                });
            }
        }
        Ok(format!("{} {}", action.done_word(), id))
    }

    /// `pdctl dashboard`: starts the dashboard and leaves it running.
    /// `Ok(true)` when it was started, `Ok(false)` when it already ran.
    pub fn dashboard(&self) -> Result<bool, BridgeError> {
        self.runner.spawn_detached(&["dashboard"])
    }

    fn json(
        &self,
        args: &[&str],
        timeout: Duration,
        accept_failed_json: bool,
    ) -> Result<Value, BridgeError> {
        let out = self.runner.run(args, timeout)?;
        if out.code != 0 {
            // `doctor` exits non-zero when something is wrong, and still says
            // what on standard output.
            if accept_failed_json {
                if let Ok(value) = serde_json::from_str::<Value>(out.stdout.trim()) {
                    return Ok(value);
                }
            }
            return Err(failure(&out));
        }
        serde_json::from_str(out.stdout.trim())
            .map_err(|e| BridgeError::BadJson(tidy(&e.to_string())))
    }
}

fn failure(out: &RunOutput) -> BridgeError {
    let message = words_of(&out.stdout)
        .map(|w| tidy(&w))
        .filter(|w| !w.is_empty())
        .unwrap_or_else(|| tidy(&out.stderr));
    BridgeError::Failed {
        code: out.code,
        message,
    }
}

// What `pdctl` says, read leniently: a key that is missing is None, and a
// key this extension does not know is ignored, so a newer `pdctl` does not
// break an older extension.

fn text_at(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        match value.get(key) {
            Some(Value::String(s)) if !s.trim().is_empty() => return Some(s.trim().to_string()),
            Some(Value::Number(n)) => return Some(n.to_string()),
            Some(Value::Object(o)) => {
                if let Some(Value::String(s)) = o.get("name").or_else(|| o.get("summary")) {
                    if !s.trim().is_empty() {
                        return Some(s.trim().to_string());
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn bool_at(value: &Value, keys: &[&str]) -> Option<bool> {
    keys.iter()
        .find_map(|k| value.get(k).and_then(Value::as_bool))
}

fn number_at(value: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter()
        .find_map(|k| value.get(k).and_then(Value::as_u64))
}

/// Where an incident stands.
#[derive(Clone, Debug, PartialEq)]
pub enum IncidentStatus {
    Triggered,
    Acknowledged,
    Resolved,
    Other(String),
}

impl IncidentStatus {
    fn parse(word: &str) -> IncidentStatus {
        match word.to_ascii_lowercase().as_str() {
            "triggered" => IncidentStatus::Triggered,
            "acknowledged" | "acked" | "ack" => IncidentStatus::Acknowledged,
            "resolved" => IncidentStatus::Resolved,
            other => IncidentStatus::Other(other.to_string()),
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self,
            IncidentStatus::Triggered | IncidentStatus::Acknowledged
        )
    }

    pub fn label(&self) -> String {
        match self {
            IncidentStatus::Triggered => "triggered".into(),
            IncidentStatus::Acknowledged => "acknowledged".into(),
            IncidentStatus::Resolved => "resolved".into(),
            IncidentStatus::Other(other) => other.clone(),
        }
    }
}

/// The runbook `pdctl` matched to an incident.
#[derive(Clone, Debug, PartialEq)]
pub struct RunbookMatch {
    pub name: String,
    pub autonomy: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Incident {
    pub id: String,
    pub number: Option<String>,
    pub title: String,
    pub urgency: Option<String>,
    /// `P1`, `P2`, ... as PagerDuty's priority names it.
    pub priority: Option<String>,
    pub status: IncidentStatus,
    pub service: Option<String>,
    pub created_at: Option<String>,
    pub runbook: Option<RunbookMatch>,
}

impl Incident {
    fn from_json(value: &Value) -> Option<Incident> {
        let id = text_at(value, &["id"])?;
        let runbook = match value
            .get("matched_runbook")
            .or_else(|| value.get("runbook"))
        {
            Some(Value::String(name)) if !name.is_empty() => Some(RunbookMatch {
                name: name.clone(),
                autonomy: None,
            }),
            Some(rb @ Value::Object(_)) => {
                let matched = bool_at(rb, &["matched"]).unwrap_or(true);
                text_at(rb, &["title", "name", "id"])
                    .filter(|_| matched)
                    .map(|name| RunbookMatch {
                        name,
                        autonomy: text_at(rb, &["autonomy"])
                            .or_else(|| text_at(value, &["autonomy_mode"])),
                    })
            }
            _ => None,
        };
        Some(Incident {
            number: text_at(value, &["incident_number", "number"]),
            title: text_at(value, &["title", "summary"]).unwrap_or_else(|| "Incident".into()),
            urgency: text_at(value, &["urgency"]),
            priority: text_at(value, &["priority"]),
            status: IncidentStatus::parse(&text_at(value, &["status"]).unwrap_or_default()),
            service: text_at(value, &["service"]),
            created_at: text_at(value, &["created_at"]),
            runbook,
            id,
        })
    }

    pub fn is_p1(&self) -> bool {
        self.priority
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case("p1"))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OnCall {
    pub user: String,
    pub schedule: Option<String>,
    pub policy: Option<String>,
    pub level: Option<u64>,
    pub until: Option<String>,
    pub is_me: bool,
}

/// What `pdctl snapshot --json` says: the open incidents and who is on call.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub configured: bool,
    pub region: Option<String>,
    pub poll_interval_secs: Option<u64>,
    /// Only the triggered and acknowledged ones, newest first as `pdctl`
    /// sent them.
    pub incidents: Vec<Incident>,
    pub oncall: Vec<OnCall>,
}

impl Default for Snapshot {
    fn default() -> Snapshot {
        Snapshot {
            configured: true,
            region: None,
            poll_interval_secs: None,
            incidents: Vec::new(),
            oncall: Vec::new(),
        }
    }
}

impl Snapshot {
    pub fn from_json(value: &Value) -> Snapshot {
        let incidents = value
            .get("incidents")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(Incident::from_json)
                    .filter(|i| i.status.is_active())
                    .collect()
            })
            .unwrap_or_default();
        let oncall = value
            .get("oncalls")
            .or_else(|| value.get("oncall"))
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| {
                        Some(OnCall {
                            user: text_at(row, &["user_name", "user"])?,
                            schedule: text_at(row, &["schedule_name", "schedule"]),
                            policy: text_at(row, &["escalation_policy", "policy"]),
                            level: number_at(row, &["level", "escalation_level"]),
                            until: text_at(row, &["end", "until"]),
                            is_me: bool_at(row, &["is_me", "me", "mine"]).unwrap_or(false),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Snapshot {
            configured: bool_at(value, &["configured"]).unwrap_or(true),
            region: text_at(value, &["region"]),
            poll_interval_secs: number_at(value, &["poll_seconds", "poll_interval_secs"]),
            incidents,
            oncall,
        }
    }

    pub fn triggered(&self) -> usize {
        self.incidents
            .iter()
            .filter(|i| i.status == IncidentStatus::Triggered)
            .count()
    }

    pub fn acknowledged(&self) -> usize {
        self.incidents
            .iter()
            .filter(|i| i.status == IncidentStatus::Acknowledged)
            .count()
    }

    pub fn me_on_call(&self) -> bool {
        self.oncall.iter().any(|o| o.is_me)
    }
}

/// What `pdctl doctor --json` says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doctor {
    pub ok: bool,
    pub configured: bool,
    /// The token or login works.
    pub authenticated: bool,
    /// Who it is signed in as.
    pub user: Option<String>,
    pub region: Option<String>,
    pub poll_interval_secs: Option<u64>,
    /// How it is signed in: "token", "oauth", ...
    pub auth: Option<String>,
    pub setup_command: Option<String>,
    /// The checks that failed, as "name: detail".
    pub problems: Vec<String>,
}

impl Doctor {
    pub fn from_json(value: &Value) -> Doctor {
        let auth = match value
            .get("auth_mode")
            .filter(|v| !v.is_null())
            .or_else(|| value.get("auth"))
        {
            Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
            Some(a @ Value::Object(_)) => {
                let how = text_at(a, &["method", "kind", "status"]);
                match (how, bool_at(a, &["ok", "valid"])) {
                    (Some(how), Some(false)) => Some(format!("{how} (not working)")),
                    (Some(how), _) => Some(how),
                    (None, Some(true)) => Some("signed in".into()),
                    (None, Some(false)) => Some("not signed in".into()),
                    (None, None) => None,
                }
            }
            _ => None,
        };
        let problems = value
            .get("checks")
            .and_then(Value::as_array)
            .map(|checks| {
                checks
                    .iter()
                    .filter(|c| bool_at(c, &["ok"]) == Some(false))
                    .map(|c| {
                        let name = text_at(c, &["name", "id"]).unwrap_or_else(|| "check".into());
                        match text_at(c, &["detail", "message"]) {
                            Some(detail) => format!("{name}: {}", tidy(&detail)),
                            None => name,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let ok = bool_at(value, &["ok"]).unwrap_or(false);
        Doctor {
            ok,
            configured: bool_at(value, &["configured"]).unwrap_or(ok),
            authenticated: bool_at(value, &["authenticated"]).unwrap_or(ok),
            user: text_at(value, &["user"]),
            region: text_at(value, &["region"]),
            poll_interval_secs: number_at(value, &["poll_seconds", "poll_interval_secs"]),
            auth,
            setup_command: text_at(value, &["setup_command"]),
            problems,
        }
    }
}

#[cfg(test)]
pub mod testing {
    //! A runner that answers from a script and remembers what it was asked.

    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;

    #[derive(Default)]
    pub struct MockRunner {
        pub calls: RefCell<Vec<Vec<String>>>,
        pub answers: RefCell<VecDeque<Result<RunOutput, BridgeError>>>,
        pub dashboards: RefCell<u32>,
    }

    impl MockRunner {
        pub fn answer(&self, stdout: &str) {
            self.answers.borrow_mut().push_back(Ok(RunOutput {
                code: 0,
                stdout: stdout.to_string(),
                stderr: String::new(),
            }));
        }

        pub fn fail(&self, code: i32, stderr: &str) {
            self.answers.borrow_mut().push_back(Ok(RunOutput {
                code,
                stdout: String::new(),
                stderr: stderr.to_string(),
            }));
        }

        pub fn error(&self, error: BridgeError) {
            self.answers.borrow_mut().push_back(Err(error));
        }

        pub fn called(&self) -> Vec<String> {
            self.calls.borrow().iter().map(|c| c.join(" ")).collect()
        }
    }

    impl PdRunner for MockRunner {
        fn run(&self, args: &[&str], _timeout: Duration) -> Result<RunOutput, BridgeError> {
            self.calls
                .borrow_mut()
                .push(args.iter().map(|a| a.to_string()).collect());
            self.answers
                .borrow_mut()
                .pop_front()
                .unwrap_or(Err(BridgeError::NotFound))
        }

        fn spawn_detached(&self, args: &[&str]) -> Result<bool, BridgeError> {
            self.calls
                .borrow_mut()
                .push(args.iter().map(|a| a.to_string()).collect());
            let mut n = self.dashboards.borrow_mut();
            *n += 1;
            Ok(*n == 1)
        }
    }

    // The extension holds its bridge by value; a test keeps a handle to the
    // runner through a shared reference.
    impl PdRunner for std::rc::Rc<MockRunner> {
        fn run(&self, args: &[&str], timeout: Duration) -> Result<RunOutput, BridgeError> {
            (**self).run(args, timeout)
        }
        fn spawn_detached(&self, args: &[&str]) -> Result<bool, BridgeError> {
            (**self).spawn_detached(args)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::MockRunner;
    use super::*;

    fn bridge() -> PdBridge<MockRunner> {
        PdBridge::new(MockRunner::default())
    }

    #[test]
    fn locator_orders_candidates() {
        let locator = Locator {
            explicit: Some("/x/pdctl".into()),
            env_bin: Some("/env/pdctl".into()),
            home: Some("/home/me".into()),
            path: Some("/a:/b".into()),
        };
        let got: Vec<String> = locator
            .candidates()
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        assert_eq!(
            got,
            vec![
                "/x/pdctl",
                "/env/pdctl",
                "/home/me/.local/bin/pdctl",
                "/opt/homebrew/bin/pdctl",
                "/usr/local/bin/pdctl",
                "/a/pdctl",
                "/b/pdctl",
            ]
        );
    }

    #[test]
    fn locator_takes_first_usable() {
        let locator = Locator {
            explicit: None,
            env_bin: Some("/env/pdctl".into()),
            home: Some("/home/me".into()),
            path: Some("/a".into()),
        };
        let found = locator.resolve(|p| p.ends_with(".local/bin/pdctl") || p.starts_with("/a"));
        assert_eq!(found, Some(PathBuf::from("/home/me/.local/bin/pdctl")));
        assert_eq!(locator.resolve(|_| false), None);
    }

    #[test]
    fn pdctl_flag_is_read() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            explicit_from_args(&args(&["--pdctl", "/p"])),
            Some("/p".into())
        );
        assert_eq!(
            explicit_from_args(&args(&["--pdctl=/q"])),
            Some("/q".into())
        );
        assert_eq!(explicit_from_args(&args(&["--pdctl"])), None);
        assert_eq!(explicit_from_args(&args(&[])), None);
    }

    #[test]
    fn ids_are_checked() {
        assert!(valid_incident_id("Q1ABC23"));
        assert!(valid_incident_id("a_b-c"));
        assert!(!valid_incident_id(""));
        assert!(!valid_incident_id("--help"));
        assert!(!valid_incident_id("a b"));
        assert!(!valid_incident_id("a;rm -rf"));
        assert!(!valid_incident_id("$(x)"));
        assert!(!valid_incident_id(&"a".repeat(65)));
    }

    #[test]
    fn action_argv_has_no_shell() {
        let b = bridge();
        b.runner.answer("{\"ok\":true}");
        b.runner.answer("{}");
        b.runner.answer("");
        assert_eq!(b.action(&Action::Ack, "Q1").unwrap(), "Acknowledged Q1");
        b.action(&Action::SNOOZE_ONE_HOUR, "Q2").unwrap();
        b.action(&Action::Resolve, "Q3").unwrap();
        assert_eq!(
            b.runner.called(),
            vec![
                "action ack Q1 --json",
                "action snooze Q2 --duration 1h --json",
                "action resolve Q3 --confirm --json",
            ]
        );
    }

    #[test]
    fn bad_id_never_runs() {
        let b = bridge();
        assert_eq!(b.action(&Action::Ack, "-x"), Err(BridgeError::BadId));
        assert!(b.runner.called().is_empty());
    }

    #[test]
    fn action_failure_uses_words() {
        let b = bridge();
        b.runner.fail(1, "boom\nsecond line");
        assert_eq!(
            b.action(&Action::Ack, "Q1"),
            Err(BridgeError::Failed {
                code: 1,
                message: "boom".into()
            })
        );
        b.runner.answer("{\"ok\":false,\"error\":\"nope\"}");
        let err = b.action(&Action::Ack, "Q1").unwrap_err();
        assert_eq!(err.to_string(), "nope");
    }

    #[test]
    fn snapshot_is_read() {
        let b = bridge();
        b.runner.answer(
            r#"{"configured":true,"region":"us","poll_seconds":30,
            "incidents":[
              {"id":"Q1","incident_number":7,"title":"DB down","urgency":"high","priority":"P1",
               "status":"triggered","service":{"name":"db"},"created_at":"2026-12-08T20:46:29Z",
               "matched_runbook":{"id":"db","title":"db-failover","autonomy":"auto"}},
              {"id":"Q2","title":"Slow","status":"acknowledged","service":"web","matched_runbook":null},
              {"id":"Q3","title":"Old","status":"resolved"}
            ],
            "oncalls":[{"user_name":"Ada","schedule_name":"Primary","level":1,"is_me":true}],
            "future_key":1}"#,
        );
        let s = b.snapshot().unwrap();
        assert_eq!(b.runner.called(), vec!["snapshot --json"]);
        assert!(s.configured);
        assert_eq!(s.region.as_deref(), Some("us"));
        assert_eq!(s.poll_interval_secs, Some(30));
        assert_eq!(s.incidents.len(), 2, "resolved is dropped");
        assert_eq!(s.incidents[0].service.as_deref(), Some("db"));
        assert_eq!(s.incidents[0].number.as_deref(), Some("7"));
        assert!(s.incidents[0].is_p1());
        assert_eq!(
            s.incidents[0].runbook,
            Some(RunbookMatch {
                name: "db-failover".into(),
                autonomy: Some("auto".into())
            })
        );
        assert_eq!(s.incidents[1].runbook, None);
        assert_eq!(s.oncall[0].user, "Ada");
        assert_eq!(s.oncall[0].schedule.as_deref(), Some("Primary"));
        assert_eq!(s.triggered(), 1);
        assert_eq!(s.acknowledged(), 1);
        assert!(s.me_on_call());
    }

    #[test]
    fn unmatched_runbook_object_is_none() {
        let v: Value = serde_json::from_str(
            r#"{"id":"Q","title":"t","status":"triggered","runbook":{"matched":false,"name":"x"}}"#,
        )
        .unwrap();
        assert_eq!(Incident::from_json(&v).unwrap().runbook, None);
    }

    #[test]
    fn doctor_is_read_even_when_it_exits_non_zero() {
        let b = bridge();
        b.runner.answer("not json");
        assert!(matches!(b.doctor(), Err(BridgeError::BadJson(_))));
        b.runner.answers.borrow_mut().push_back(Ok(RunOutput {
            code: 1,
            stdout: r#"{"ok":false,"configured":false,"authenticated":false,"auth_mode":null,"auth":{"ok":false},
              "checks":[{"name":"token","ok":false,"detail":"missing"},{"name":"net","ok":true}]}"#
                .into(),
            stderr: String::new(),
        }));
        let d = b.doctor().unwrap();
        assert!(!d.ok && !d.configured);
        assert_eq!(d.auth.as_deref(), Some("not signed in"));
        assert_eq!(d.problems, vec!["token: missing"]);
        assert_eq!(b.runner.called()[1], "doctor --json");
    }

    #[test]
    fn snapshot_non_zero_is_a_failure() {
        let b = bridge();
        b.runner.fail(2, "auth failed");
        assert_eq!(b.snapshot().unwrap_err().to_string(), "auth failed");
    }

    #[test]
    fn dashboard_starts_once() {
        let b = bridge();
        assert_eq!(b.dashboard(), Ok(true));
        assert_eq!(b.dashboard(), Ok(false));
        assert_eq!(b.runner.called(), vec!["dashboard", "dashboard"]);
    }

    #[test]
    fn tidy_shortens_and_strips() {
        assert_eq!(tidy("\n  hello\u{7} world \nmore"), "hello world");
        assert!(tidy(&"x".repeat(1000)).ends_with("..."));
    }

    #[test]
    fn duration_words() {
        assert_eq!(duration_word(3600), "1h");
        assert_eq!(duration_word(5400), "90m");
        assert_eq!(duration_word(45), "45s");
    }

    #[test]
    fn extract_loopback_url_validates_strictly() {
        assert_eq!(
            extract_loopback_url(
                "PagerDuty dashboard: http://127.0.0.1:51234/  (Ctrl-C to stop)\n"
            )
            .as_deref(),
            Some("http://127.0.0.1:51234/")
        );
        assert_eq!(
            extract_loopback_url("PagerDuty dashboard: https://evil.example:51234/"),
            None
        );
        assert_eq!(extract_loopback_url("http://127.0.0.1:0/"), None);
    }
}
