// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! `vrelay permissions`: sets up the macOS permissions remote calls are most
//! likely to need, at this Mac's terminal, before a call runs into them.
//!
//! The terminal never asks macOS itself: a dialog it caused would be for
//! the terminal app, not for Vitruvian Relay. It writes a request
//! ([`write_request`], `permission-request.json` in the state folder) and
//! sends the running agent a `SIGHUP`; the agent ([`answer_then_read`])
//! takes the request, makes macOS ask (privacy.rs `act_on_request`), and
//! then reads the permissions again for `status.json`, where this command
//! watches for the answers.
//!
//! Only this command (and the offer after `vrelay login`) writes a request:
//! no remote call and no `vrelay mcp` tool can, and a request names services
//! (`desktop`, `applescript`, …), never paths. Full Disk Access is never in
//! one: macOS has no dialog for it, so this command opens System Settings
//! and shows the app in the Finder instead.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};

use crate::config::Config;
use crate::privacy::{self, Asker, Probe, Report, Service, State};
use crate::Result;

/// The request's file name, in the state folder.
pub const REQUEST_FILE: &str = "permission-request.json";
/// A request older than this is dropped unread: nobody is waiting for it.
pub const REQUEST_MAX_AGE_SECS: u64 = 300;
/// How long the command waits for the answers.
pub const WAIT_SECS: u64 = 120;
/// How long it waits for the agent's first permission read, when it has
/// none yet (it was just started).
const FIRST_READ_SECS: u64 = 10;

const NOT_RUNNING: &str =
    "vrelay is not running on this Mac. Run the install again, then try once more.";
const NOT_A_TERMINAL: &str = "Run this in a terminal on the Mac to set them up.";
const TIMED_OUT: &str = "Some questions weren't answered. Run vrelay permissions again any time.";

/// Where the installer puts the app (scripts `Paths.app`), under `home`.
pub fn app_path(home: &Path) -> PathBuf {
    home.join(".local/share/vrelay/Vitruvian Relay.app")
}

/// Writes the request for `items` (0600, through a temporary file and a
/// rename, so the agent never reads half of one). Only their keys go in,
/// each once; Full Disk Access is left out.
pub fn write_request(dir: &Path, items: &[Service], now: u64) -> Result<()> {
    let keys: Vec<&str> = privacy::ALL
        .into_iter()
        .filter(|s| *s != Service::FullDiskAccess && items.contains(s))
        .map(Service::key)
        .collect();
    let body = json!({"created_at": now, "items": keys});
    crate::state::write_private(&dir.join(REQUEST_FILE), body.to_string().as_bytes())
}

/// Takes the request, if there is one: the file is removed whatever it
/// holds. `None` if there is none, it is not a plain file, it does not
/// parse, it is older than [`REQUEST_MAX_AGE_SECS`], or it names nothing
/// this version can ask about. Keys it does not know, and Full Disk Access,
/// are skipped.
pub fn take_request(dir: &Path, now: u64) -> Option<Vec<Service>> {
    let path = dir.join(REQUEST_FILE);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    let bytes = meta
        .file_type()
        .is_file()
        .then(|| std::fs::read(&path).ok())
        .flatten();
    let _ = std::fs::remove_file(&path);
    let v: Value = serde_json::from_slice(&bytes?).ok()?;
    let created = v.get("created_at")?.as_u64()?;
    if now.saturating_sub(created) > REQUEST_MAX_AGE_SECS {
        return None;
    }
    let keys: Vec<&str> = v
        .get("items")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let items: Vec<Service> = privacy::ALL
        .into_iter()
        .filter(|s| *s != Service::FullDiskAccess && keys.contains(&s.key()))
        .collect();
    (!items.is_empty()).then_some(items)
}

/// What `vrelay run` does each time it reads the permissions (at start, on
/// every `SIGHUP` and once a minute, on a blocking thread): first it acts
/// on a waiting request, which may show macOS's dialogs and wait for them,
/// then it reads, so the report has the answers.
pub fn answer_then_read(
    dir: &Path,
    home: &Path,
    asker: &dyn Asker,
    probe: &dyn Probe,
    now: &dyn Fn() -> u64,
    log: &dyn Fn(&str),
) -> Report {
    if let Some(items) = take_request(dir, now()) {
        let keys: Vec<&str> = items.iter().map(|s| s.key()).collect();
        log(&format!(
            "asking macOS about: {} (vrelay permissions)",
            keys.join(", ")
        ));
        privacy::act_on_request(&items, home, asker);
    }
    privacy::report(probe, now())
}

/// Opens things for the person: [`SystemOpener`], or a test's fake.
pub trait Opener {
    /// Opens a URL (a System Settings pane).
    fn open_url(&self, url: &str);
    /// Shows `path` selected in a Finder window.
    fn reveal(&self, path: &Path);
}

/// `/usr/bin/open`.
pub struct SystemOpener;

impl Opener for SystemOpener {
    fn open_url(&self, url: &str) {
        let _ = std::process::Command::new("/usr/bin/open")
            .arg(url)
            .status();
    }
    fn reveal(&self, path: &Path) {
        let _ = std::process::Command::new("/usr/bin/open")
            .arg("-R")
            .arg(path)
            .status();
    }
}

/// What the command needs from the running agent: [`SystemStatus`] (its
/// `status.json`), or a test's fake.
pub trait AgentStatus {
    /// Whether a `vrelay run` is running (a fresh status, its pid alive).
    fn running(&self, now: u64) -> bool;
    /// Sends it a `SIGHUP`, which makes it look for the request now.
    fn nudge(&self, now: u64) -> bool;
    /// Its last permission report, while that is recent.
    fn permissions(&self, now: u64) -> Option<Report>;
}

/// The agent as `status.json` in the state folder tells it.
pub struct SystemStatus<'a> {
    pub dir: &'a Path,
}

impl AgentStatus for SystemStatus<'_> {
    fn running(&self, now: u64) -> bool {
        crate::status::agent_pid(self.dir, now).is_some()
    }
    fn nudge(&self, now: u64) -> bool {
        crate::status::nudge_agent(self.dir, now)
    }
    fn permissions(&self, now: u64) -> Option<Report> {
        crate::status::permissions(self.dir, now)
    }
}

/// Prints `prompt` and reads one answer. Empty is `default`; otherwise yes
/// only for an answer starting with `y`. No input left (end of file) is
/// always no: nobody is there to agree.
fn ask(input: &mut dyn BufRead, out: &mut dyn Write, prompt: &str, default: bool) -> bool {
    let _ = write!(out, "{prompt}");
    let _ = out.flush();
    let mut line = String::new();
    match input.read_line(&mut line) {
        Ok(0) | Err(_) => false,
        Ok(_) => {
            let a = line.trim().to_lowercase();
            if a.is_empty() {
                default
            } else {
                a.starts_with('y')
            }
        }
    }
}

/// After a successful `vrelay login`: on a terminal, asks whether to set up
/// the permissions now (yes by default). Never asks anything otherwise.
pub fn offer_after_login(interactive: bool, input: &mut dyn BufRead, out: &mut dyn Write) -> bool {
    interactive && ask(input, out, "Set up macOS permissions now? [Y/n] ", true)
}

/// Desktop, Documents and Downloads, whichever the rules let the file tools
/// reach into. Rules that do not load offer none.
fn reachable_folders(cfg: &Config) -> Vec<Service> {
    let Some(mut rules) = crate::rules::load_quietly(&cfg.dir) else {
        return Vec::new();
    };
    rules.set_guard(crate::rules::Guard::new(cfg));
    [
        (Service::Desktop, "~/Desktop"),
        (Service::Documents, "~/Documents"),
        (Service::Downloads, "~/Downloads"),
    ]
    .into_iter()
    .filter(|(_, f)| rules.reaches_into(f))
    .map(|(s, _)| s)
    .collect()
}

fn state_of(r: &Report, s: Service) -> State {
    r.items
        .iter()
        .find(|(x, _)| *x == s)
        .map_or(State::Unknown, |(_, st)| *st)
}

/// The questions about the optional ones, in this order.
fn optional_question(s: Service) -> Option<&'static str> {
    match s {
        Service::AppleScript => Some("Let remote calls control other apps with AppleScript?"),
        Service::Accessibility => Some(
            "Let remote calls press keys and click for you? This also lets them read what apps show.",
        ),
        Service::ScreenRecording => Some("Let remote calls see your screen?"),
        Service::FullDiskAccess => Some(
            "Give remote calls Full Disk Access? This reaches everything, including Mail, \
             Messages and other apps' data. Most people should say no.",
        ),
        _ => None,
    }
}

/// `vrelay permissions`, reading the agent's `status.json` in `cfg.dir`.
pub fn run(
    cfg: &Config,
    interactive: bool,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    opener: &dyn Opener,
    now: &dyn Fn() -> u64,
    sleep: &dyn Fn(Duration),
) -> Result<()> {
    let agent = SystemStatus { dir: &cfg.dir };
    run_with(cfg, interactive, input, out, opener, &agent, now, sleep)
}

/// [`run`] with the agent given.
#[allow(clippy::too_many_arguments)]
pub fn run_with(
    cfg: &Config,
    interactive: bool,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    opener: &dyn Opener,
    agent: &dyn AgentStatus,
    now: &dyn Fn() -> u64,
    sleep: &dyn Fn(Duration),
) -> Result<()> {
    let w = |out: &mut dyn Write, s: &str| -> Result<()> {
        out.write_all(s.as_bytes())
            .and_then(|()| out.flush())
            .map_err(|e| format!("write to the terminal: {e}"))
    };
    if !agent.running(now()) {
        return Err(NOT_RUNNING.into());
    }
    // A just-started agent has not finished its first read yet.
    let start = now();
    let current = loop {
        if let Some(r) = agent.permissions(now()) {
            break r;
        }
        if now().saturating_sub(start) >= FIRST_READ_SECS {
            return Err(
                "vrelay has not checked the macOS permissions yet. Try again in a minute.".into(),
            );
        }
        sleep(Duration::from_secs(1));
    };
    w(out, &privacy::render(&current))?;
    if !interactive {
        return w(out, &format!("{NOT_A_TERMINAL}\n"));
    }

    let mut chosen: Vec<Service> = Vec::new();
    let mut offered = false;
    let recommended: Vec<Service> = reachable_folders(cfg)
        .into_iter()
        .filter(|s| state_of(&current, *s) == State::NotAsked)
        .collect();
    if !recommended.is_empty() {
        offered = true;
        let labels: Vec<&str> = recommended.iter().map(|s| s.label()).collect();
        let prompt = format!(
            "macOS will now ask about: {}. Click Allow for each one you want remote calls to \
             reach. Continue? [Y/n] ",
            labels.join(", ")
        );
        if ask(input, out, &prompt, true) {
            chosen.extend(&recommended);
        }
    }
    for s in [
        Service::AppleScript,
        Service::Accessibility,
        Service::ScreenRecording,
        Service::FullDiskAccess,
    ] {
        if state_of(&current, s) == State::Allowed {
            continue;
        }
        let Some(q) = optional_question(s) else {
            continue;
        };
        offered = true;
        if !ask(input, out, &format!("{q} [y/N] "), false) {
            continue;
        }
        if s == Service::FullDiskAccess {
            opener.open_url(&s.settings_url());
            opener.reveal(&app_path(&cfg.home));
            w(
                out,
                "Click + below the list in System Settings, then drag Vitruvian Relay from the \
                 Finder window into it.\n",
            )?;
        } else {
            chosen.push(s);
        }
    }
    if !offered {
        return w(out, "Nothing left to set up.\n");
    }
    if chosen.is_empty() {
        return Ok(());
    }

    let asked_at = now();
    write_request(&cfg.dir, &chosen, asked_at)?;
    if !agent.nudge(now()) {
        return Err(NOT_RUNNING.into());
    }
    w(
        out,
        "Answer the questions macOS shows on this Mac's screen.\n",
    )?;
    // Only a read the agent made after the request counts: one from before
    // may already say "unknown" for something it is about to ask.
    let mut last = None;
    while now().saturating_sub(asked_at) < WAIT_SECS {
        sleep(Duration::from_secs(1));
        let Some(r) = agent
            .permissions(now())
            .filter(|r| r.checked_at >= asked_at)
        else {
            continue;
        };
        if chosen.iter().all(|s| state_of(&r, *s) != State::NotAsked) {
            return w(out, &privacy::render(&r));
        }
        last = Some(r);
    }
    if let Some(r) = last {
        w(out, &privacy::render(&r))?;
    }
    w(out, &format!("{TIMED_OUT}\n"))
}
