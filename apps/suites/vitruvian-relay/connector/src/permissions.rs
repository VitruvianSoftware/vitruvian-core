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
//! likely to need, at this Mac, before a call runs into them.
//!
//! At a screen session (not over SSH), `vrelay permissions` opens the setup
//! window ([`SetupWindow`]): the setup app shipped in the vrelay app's
//! [`HELPERS`] folder, which lists the permissions and their status. So does
//! opening the app itself (`vrelay` with no arguments, as a double-click
//! does). `--terminal`, an SSH session, a release without the setup app, or a
//! failed `open` runs the same steps in the terminal instead ([`run`]).
//!
//! Neither the terminal nor the window asks macOS itself: a dialog they
//! caused would be for the terminal or the setup app, not for Vitruvian
//! Desktop Relay. They write a request ([`create_request`],
//! `permission-request.json` in the state folder, with an id; it never
//! replaces one that is still waiting) and send the running agent a
//! `SIGHUP`. The agent ([`ask_and_read`], on each permission read) takes the
//! request and makes macOS ask on a thread of its own ([`Asking`]), so a
//! dialog nobody answers never holds up the reads or `status.json`; while it
//! waits, the report says what it is asking about. When the asking is done
//! the report names the request's id (`handled`), and whoever wrote it, which
//! watches `status.json` for it, shows the answers.
//!
//! The setup window reaches the agent through two hidden modes of this
//! command: `--report` ([`report_json`]) nudges the agent and prints its
//! latest report as one line of JSON at once, and `--ask <key>` ([`ask_one`])
//! writes a request for one permission and waits until the agent has asked,
//! withdrawing it if the agent doesn't take it in [`TAKE_SECS`] or if the
//! command is stopped. If the agent took it and then lost it (it restarted,
//! say), the command notices from its reports ([`LostWatch`]) and gives up at
//! once.
//!
//! Only this command (its window, its hidden modes, and the offer after
//! `vrelay login`) writes a request: no remote call and no `vrelay mcp` tool
//! can, and a request names services (`desktop`, `applescript`, …), never
//! paths. Full Disk Access is never in one: macOS has no dialog for it.
//! Accessibility and Screen Recording can only be finished in System Settings
//! too (macOS adds the app to the list switched off, or shows nothing from a
//! background program). So once the dialogs are done, the terminal flow walks
//! through whichever of the three were chosen and are not allowed, one System
//! Settings pane at a time (the app shown in the Finder with the first),
//! asking the agent to read again every two seconds until the item is allowed
//! or 180 seconds have passed, then moving on. Nothing opens in System
//! Settings while the questions are asked. The window opens those panes from
//! its rows instead.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use crate::bridge::Log;
use crate::config::Config;
use crate::link::ReadAgain;
use crate::privacy::{self, Asker, AskingNow, Probe, Report, Service, State, StateWire};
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
/// The longest request id taken from the file.
const MAX_ID_LEN: usize = 64;

const NOT_RUNNING: &str =
    "vrelay is not running on this Mac. Run the install again, then try once more.";
const NOT_A_TERMINAL: &str = "Run this in a terminal on the Mac to set them up.";
const LOST_IN_TERMINAL: &str =
    "vrelay restarted or couldn't ask, so macOS won't show these questions. Run vrelay permissions again.";
const TIMED_OUT: &str = "Some questions weren't answered. Run vrelay permissions again any time.";
const NO_SYSTEM_EVENTS: &str =
    "Couldn't ask about AppleScript: System Events didn't start. Try again in a minute.";
const NO_APPLESCRIPT_QUESTION: &str = "macOS didn't show the AppleScript question.";

/// Where the installer puts the app (scripts `Paths.app`), under `home`.
pub fn app_path(home: &Path) -> PathBuf {
    home.join(".local/share/vrelay/Vitruvian Desktop Relay.app")
}

/// A request from `vrelay permissions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Random; the agent names it in its report once it has asked.
    pub id: String,
    pub items: Vec<Service>,
}

/// 16 random hex digits (the time and process id if the system has no
/// randomness to give).
fn new_id() -> String {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 8];
    if ring::rand::SystemRandom::new().fill(&mut b).is_ok() {
        return b.iter().map(|x| format!("{x:02x}")).collect();
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("{nanos:x}{:x}", std::process::id())
}

/// The request's id and file contents. Only the keys go in, each once; Full
/// Disk Access is left out.
fn request_body(items: &[Service], now: u64) -> (String, Vec<u8>) {
    let keys: Vec<&str> = privacy::ALL
        .into_iter()
        .filter(|s| *s != Service::FullDiskAccess && items.contains(s))
        .map(Service::key)
        .collect();
    let id = new_id();
    let body = json!({"id": id, "created_at": now, "items": keys});
    (id, body.to_string().into_bytes())
}

/// Writes a request for `items` (0600, through a temporary file and a
/// rename, so the agent never reads half of one) and returns its id. A
/// request already there is replaced: callers that must not do that use
/// [`create_request`].
pub fn write_request(dir: &Path, items: &[Service], now: u64) -> Result<String> {
    let (id, body) = request_body(items, now);
    crate::state::write_private(&dir.join(REQUEST_FILE), &body)?;
    Ok(id)
}

/// Why [`create_request`] did not write one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateError {
    /// A request that has not expired is already waiting for the agent.
    Busy,
    /// The file could not be written.
    Failed(String),
}

/// Writes a request like [`write_request`], but never over one that is
/// waiting: the file is made with a hard link, which fails if the name is
/// taken, so two commands at the same instant cannot both succeed. A file
/// there that the agent would drop (older than [`REQUEST_MAX_AGE_SECS`], or
/// damaged) is removed ([`clear_dead_request`]) and the write tried once
/// more; otherwise [`CreateError::Busy`].
pub fn create_request(
    dir: &Path,
    items: &[Service],
    now: u64,
) -> std::result::Result<String, CreateError> {
    let (id, body) = request_body(items, now);
    let path = dir.join(REQUEST_FILE);
    for attempt in 0..2 {
        match create_new_private(&path, &body) {
            Ok(()) => return Ok(id),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if attempt == 1 {
                    return Err(CreateError::Busy);
                }
                clear_dead_request(dir, now)?;
            }
            Err(e) => return Err(CreateError::Failed(e.to_string())),
        }
    }
    Err(CreateError::Busy)
}

/// What is at the request file's name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Found {
    Nothing,
    /// A request the agent will still take.
    Waiting,
    /// One it would drop unread: stale, damaged, or not a file at all.
    Dead,
}

fn find_request(dir: &Path, now: u64) -> Found {
    if std::fs::symlink_metadata(dir.join(REQUEST_FILE)).is_err() {
        Found::Nothing
    } else if request_pending(dir, now) {
        Found::Waiting
    } else {
        Found::Dead
    }
}

/// Removes a request that [`find_request`] found dead. [`CreateError::Busy`]
/// if one is waiting.
fn clear_dead_request(dir: &Path, now: u64) -> std::result::Result<(), CreateError> {
    let _lock = lock_removal(dir);
    clear_found(dir, find_request(dir, now))
}

/// The second half of [`clear_dead_request`]. If nothing was found (another
/// command cleared it first), nothing may be removed: a new request can have
/// appeared since.
pub(crate) fn clear_found(dir: &Path, found: Found) -> std::result::Result<(), CreateError> {
    let path = dir.join(REQUEST_FILE);
    match found {
        Found::Nothing => return Ok(()),
        Found::Waiting => return Err(CreateError::Busy),
        Found::Dead => {}
    }
    let gone = if path.is_dir() && !path.is_symlink() {
        std::fs::remove_dir(&path)
    } else {
        std::fs::remove_file(&path)
    };
    match gone {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(CreateError::Failed(e.to_string()))
        }
        _ => Ok(()),
    }
}

/// How much earlier than the request an older agent's "asking since" may be
/// ([`is_asking`]).
const SINCE_SLACK_SECS: u64 = 5;

/// The lock file for [`lock_removal`], in the state folder. Never removed: a
/// lock on a deleted file would keep nobody out.
const REMOVAL_LOCK_FILE: &str = ".permission-request.lock";
/// How long [`lock_removal`] waits. The holder only reads and removes one
/// small file, so this long means it was paused (Ctrl-Z) while holding it.
pub(crate) const REMOVAL_LOCK_WAIT: Duration = Duration::from_secs(2);

/// Held while the request file is looked at and then removed, so the file
/// removed is the one looked at. Every removal takes it ([`take_request`],
/// [`withdraw_request`], [`clear_dead_request`]). Writing one doesn't need
/// to: [`create_new_private`] can't replace a file, so as long as there was
/// one to look at, a new request can't appear before the removal. (If there
/// was none, one can: then nothing may be removed.)
///
/// An advisory `flock`, released when dropped or when the process ends.
/// `None` if it can't be had within [`REMOVAL_LOCK_WAIT`]: the caller goes
/// ahead anyway, so a paused command can't stop the agent's reads. (That
/// command, once it goes on, may then remove a request written since. Whoever
/// wrote that one is told it was lost: [`LostWatch`].)
pub(crate) fn lock_removal(dir: &Path) -> Option<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(dir.join(REMOVAL_LOCK_FILE))
        .ok()?;
    let started = std::time::Instant::now();
    loop {
        match f.try_lock() {
            Ok(()) => return Some(f),
            Err(std::fs::TryLockError::WouldBlock) if started.elapsed() < REMOVAL_LOCK_WAIT => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return None,
        }
    }
}

/// Writes `bytes` to a new file at `path` (0600) if nothing is there: to a
/// temporary file of its own, synced, then a hard link to `path` (atomic, and
/// `AlreadyExists` if the name is taken), then the temporary name removed.
fn create_new_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    if let Some(dir) = path.parent() {
        crate::state::ensure_dir(dir).map_err(std::io::Error::other)?;
        remove_stale_temporaries(dir, std::time::SystemTime::now());
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let tmp = path.with_file_name(format!(
        ".{REQUEST_FILE}.{}.{}.{nanos}.tmp",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    let linked = f
        .write_all(bytes)
        .and_then(|()| f.sync_all())
        .and_then(|()| std::fs::hard_link(&tmp, path));
    let _ = std::fs::remove_file(&tmp);
    if linked.is_ok() {
        crate::state::sync_dir(path);
    }
    linked
}

/// How old a leftover temporary request file must be before it is removed.
/// Writing one takes well under a second, so one this old belongs to a
/// command that was killed (SIGKILL) between making it and removing it.
pub const STALE_TEMPORARY_SECS: u64 = 60;

/// Removes the temporary request files ([`create_new_private`]'s
/// `.permission-request.json.*.tmp`) in `dir` last changed more than
/// [`STALE_TEMPORARY_SECS`] before `now`. Each holds a request nobody will
/// send, so nothing waits on them. Best effort: what can't be read or
/// removed stays.
pub fn remove_stale_temporaries(dir: &Path, now: std::time::SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let prefix = format!(".{REQUEST_FILE}.");
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(&prefix) || !name.ends_with(".tmp") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let stale = meta.is_file()
            && meta
                .modified()
                .ok()
                .and_then(|m| now.duration_since(m).ok())
                .is_some_and(|age| age > Duration::from_secs(STALE_TEMPORARY_SECS));
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Takes the request, if there is one: the file is removed whatever it
/// holds. `None` if there is none, it is not a plain file, it does not
/// parse or has no id, it is older than [`REQUEST_MAX_AGE_SECS`], or it
/// names nothing this version can ask about. Keys it does not know, and
/// Full Disk Access, are skipped.
pub fn take_request(dir: &Path, now: u64) -> Option<Request> {
    let path = dir.join(REQUEST_FILE);
    // Nearly every read finds none: no lock for those.
    std::fs::symlink_metadata(&path).ok()?;
    let bytes = {
        let _lock = lock_removal(dir);
        let bytes = std::fs::symlink_metadata(&path)
            .ok()?
            .file_type()
            .is_file()
            .then(|| std::fs::read(&path).ok())
            .flatten();
        let _ = std::fs::remove_file(&path);
        bytes
    };
    let v: Value = serde_json::from_slice(&bytes?).ok()?;
    let created = v.get("created_at")?.as_u64()?;
    if now.saturating_sub(created) > REQUEST_MAX_AGE_SECS {
        return None;
    }
    let id = v
        .get("id")?
        .as_str()
        .filter(|i| !i.is_empty() && i.len() <= MAX_ID_LEN)?
        .to_string();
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
    (!items.is_empty()).then_some(Request { id, items })
}

/// The agent's asking: at most one request at a time, each on a thread of
/// its own, so a dialog nobody answers holds up nothing else.
#[derive(Default)]
pub struct Asking {
    state: Mutex<AskState>,
}

#[derive(Default)]
struct AskState {
    now: Option<AskingNow>,
    /// The last [`privacy::HANDLED_KEPT`] finished request ids, oldest first.
    handled: std::collections::VecDeque<String>,
}

impl Asking {
    /// If nothing is being asked about, takes a waiting request and starts
    /// asking about it on a new thread, which calls `done` when finished
    /// (so the answers are read at once). While a request is being asked
    /// about, a new one stays on disk until then. True if it started one.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        self: &Arc<Self>,
        dir: &Path,
        home: &Path,
        asker: Arc<dyn Asker + Send + Sync>,
        now: u64,
        log: Log,
        done: ReadAgain,
    ) -> bool {
        let req = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.now.is_some() {
                return false;
            }
            let Some(req) = take_request(dir, now) else {
                return false;
            };
            st.now = Some(AskingNow {
                id: Some(req.id.clone()),
                items: req.items.clone(),
                since: now,
            });
            req
        };
        let keys: Vec<&str> = req.items.iter().map(|s| s.key()).collect();
        log(&format!(
            "asking macOS about: {} (vrelay permissions)",
            keys.join(", ")
        ));
        let (me, home) = (self.clone(), home.to_path_buf());
        let thread_log = log.clone();
        let spawned = std::thread::Builder::new()
            .name("vrelay-permissions".into())
            .spawn(move || {
                let asked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    privacy::act_on_request(&req.items, &home, &*asker)
                }));
                if asked.is_err() {
                    thread_log("asking macOS about the permissions failed (a panic)");
                }
                me.finish(req.id);
                done();
            });
        if let Err(e) = spawned {
            log(&format!("could not start asking macOS: {e}"));
            self.state.lock().unwrap_or_else(|e| e.into_inner()).now = None;
            return false;
        }
        true
    }

    fn finish(&self, id: String) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.now = None;
        st.handled.push_back(id);
        while st.handled.len() > privacy::HANDLED_KEPT {
            st.handled.pop_front();
        }
    }

    /// What is being asked about, and the requests finished lately (oldest
    /// first).
    pub fn snapshot(&self) -> (Option<AskingNow>, Vec<String>) {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        (st.now.clone(), st.handled.iter().cloned().collect())
    }
}

/// What `vrelay run` does each time it reads the permissions (at start, on
/// every `SIGHUP`, once a minute, and when asking finishes, on a blocking
/// thread): starts asking about a waiting request, if nothing is being
/// asked about yet, then reads. The report says what is still being asked
/// about and which request was last finished, both as they were before the
/// read began, so a report naming a request has its answers.
#[allow(clippy::too_many_arguments)]
pub fn ask_and_read(
    asking: &Arc<Asking>,
    dir: &Path,
    home: &Path,
    asker: Arc<dyn Asker + Send + Sync>,
    probe: &dyn Probe,
    now: &dyn Fn() -> u64,
    uptime: &dyn Fn() -> Duration,
    log: Log,
    done: &ReadAgain,
) -> Report {
    asking.start(dir, home, asker, now(), log, done.clone());
    // In this order: see `Report::began`.
    let began = uptime();
    let (now_asking, handled) = asking.snapshot();
    let mut r = privacy::report(probe, now());
    r.began = Some(began);
    r.asking = now_asking;
    r.handled = handled.last().cloned();
    r.handled_recent = handled;
    r
}

/// What `vrelay run` reads the permissions with (its `PermissionCheck`): each
/// call starts asking about a waiting request, then reads through a new
/// [`privacy::ChildProbe`] over `child`, so the reading is done by a fresh
/// process every time and never by this one (a long-running process gets the
/// answers macOS gave it at its first read, whatever changes later). There
/// is deliberately no way to give it a [`Probe`] of its own.
pub fn agent_check(
    dir: PathBuf,
    home: PathBuf,
    asker: Arc<dyn Asker + Send + Sync>,
    child: Arc<dyn privacy::ProbeChild>,
    now: Arc<dyn Fn() -> u64 + Send + Sync>,
    log: Log,
) -> crate::link::PermissionCheck {
    let asking = Arc::new(Asking::default());
    let health = Arc::new(privacy::ProbeHealth::default());
    // AppleScript's last definite answer, for while System Events is not
    // running (the check then has none).
    let memory = privacy::AppleScriptMemory::default();
    Arc::new(move |done| {
        let probe = privacy::ChildProbe::new(child.clone(), log.clone(), health.clone());
        let probe = privacy::RememberingProbe {
            inner: &probe,
            memory: &memory,
        };
        ask_and_read(
            &asking,
            &dir,
            &home,
            asker.clone(),
            &probe,
            &*now,
            &crate::state::uptime,
            log.clone(),
            done,
        )
    })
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

/// The setup window's app, inside the vrelay app's [`HELPERS`]. The release
/// (scripts `bundle.rs`) puts it there under this name, and uses these two.
pub const SETUP_APP_NAME: &str = "Vitruvian Desktop Relay Setup.app";
/// Where nested apps go, relative to the app.
pub const HELPERS: &str = "Contents/Helpers";

/// What is said on stderr when `open` fails, before the fallback.
pub const COULDNT_OPEN: &str = "Couldn't open the setup window";

/// What `vrelay permissions` prints once the setup window is open.
pub const OPENED_WINDOW: &str =
    "Opened the setup window. To do it here instead: vrelay permissions --terminal";

/// Opens an app: [`SystemOpener`], or a test's fake.
pub trait AppLauncher {
    /// Opens the app at `app`. False if it did not open.
    fn open_app(&self, app: &Path) -> bool;
}

impl AppLauncher for SystemOpener {
    fn open_app(&self, app: &Path) -> bool {
        std::process::Command::new("/usr/bin/open")
            .arg(app)
            .status()
            .is_ok_and(|s| s.success())
    }
}

/// Where the setup app is: next to this program's own app (`exe` is
/// `<app>/Contents/MacOS/vrelay`, already resolved through any link, such as
/// `~/.local/share/vrelay/vrelay`), else in the installed app under `home`.
/// None when this release ships without it.
pub fn setup_app_path(
    exe: Option<&Path>,
    home: &Path,
    exists: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let own = exe
        .filter(|e| e.parent().and_then(Path::file_name) == Some("MacOS".as_ref()))
        .and_then(|e| e.parent()?.parent())
        .map(|contents| contents.join("Helpers").join(SETUP_APP_NAME));
    let installed = app_path(home).join(HELPERS).join(SETUP_APP_NAME);
    own.into_iter().chain([installed]).find(|p| exists(p))
}

/// Whether someone can be at the Mac's screen: not an SSH session (none of
/// `SSH_CONNECTION`, `SSH_CLIENT` and `SSH_TTY`, an empty one counting as
/// unset).
pub fn screen_session(env: &dyn Fn(&str) -> Option<String>) -> bool {
    ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"]
        .iter()
        .all(|k| env(k).is_none_or(|v| v.is_empty()))
}

/// What finds and opens the setup window: all of it injected, so a test
/// reaches no real app, file or environment.
pub struct SetupWindow<'a> {
    pub env: &'a dyn Fn(&str) -> Option<String>,
    /// This program's own path, resolved (`current_exe`, links followed).
    pub exe: Option<PathBuf>,
    pub home: &'a Path,
    pub exists: &'a dyn Fn(&Path) -> bool,
    pub launcher: &'a dyn AppLauncher,
}

impl SetupWindow<'_> {
    fn app(&self) -> Option<PathBuf> {
        setup_app_path(self.exe.as_deref(), self.home, self.exists)
    }

    /// `vrelay permissions` (and the offer after `vrelay login`): opens the
    /// setup window and says so, when there is a screen session, the setup
    /// app exists and `terminal` (`--terminal`) is not given. False means
    /// run the terminal flow: any of those fails, or `open` did.
    pub fn open_for_permissions(
        &self,
        terminal: bool,
        out: &mut dyn Write,
        err: &mut dyn Write,
    ) -> bool {
        if terminal || !screen_session(self.env) {
            return false;
        }
        let Some(app) = self.app() else {
            return false;
        };
        if !self.launcher.open_app(&app) {
            let _ = writeln!(err, "{COULDNT_OPEN}; asking in the terminal instead.");
            return false;
        }
        let _ = writeln!(out, "{OPENED_WINDOW}");
        let _ = out.flush();
        true
    }

    /// `vrelay` with no arguments: it was opened as an app (LaunchServices
    /// passes none, and launchd's environment, so no SSH variables) when
    /// stdin, stdout and stderr are all not terminals and this is a screen
    /// session. A script or cron job, or `ssh mac vrelay` without a tty, is
    /// not. Then it opens the setup window; true if it did. Otherwise (a
    /// terminal, SSH, no setup app, or `open` failing, which is said on
    /// `err`) the caller prints usage.
    pub fn open_when_launched_as_app(&self, terminals: [bool; 3], err: &mut dyn Write) -> bool {
        if terminals.iter().any(|t| *t) || !screen_session(self.env) {
            return false;
        }
        let Some(app) = self.app() else {
            return false;
        };
        if self.launcher.open_app(&app) {
            return true;
        }
        let _ = writeln!(err, "{COULDNT_OPEN}.");
        false
    }
}

/// What the command needs from the running agent: [`SystemStatus`] (its
/// `status.json`), or a test's fake.
pub trait AgentStatus {
    /// Whether a `vrelay run` is running (a fresh status, its pid alive).
    fn running(&self, now: u64) -> bool;
    /// Makes it read the permissions again now, and take the request if one
    /// waits (`SIGUSR1`: it does nothing else, so it is safe every two
    /// seconds; see [`crate::status::nudge_permissions`]).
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
        crate::status::nudge_permissions(self.dir, now)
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
const OPTIONAL: [(Service, &str); 4] = [
    (
        Service::AppleScript,
        "Let remote calls control other apps with AppleScript?",
    ),
    (
        Service::Accessibility,
        "Let remote calls press keys and click for you? This also lets them read what apps show.",
    ),
    (
        Service::ScreenRecording,
        "Let remote calls see your screen?",
    ),
    (
        Service::FullDiskAccess,
        "Give remote calls Full Disk Access? This reaches everything, including Mail, \
         Messages and other apps' data. Most people should say no.",
    ),
];

/// What the pane is called in System Settings → Privacy & Security.
pub(crate) fn pane_name(s: Service) -> &'static str {
    match s {
        Service::FullDiskAccess => "Full Disk Access",
        Service::Desktop | Service::Documents | Service::Downloads => "Files & Folders",
        Service::AppleScript => "Automation",
        Service::Accessibility => "Accessibility",
        Service::ScreenRecording => "Screen & System Audio Recording",
    }
}

/// What to say after the wait about AppleScript, if it was chosen: still
/// unknown means macOS could not ask at all; still not asked means it showed
/// nothing. (`answered`: the last report came after the asking was done.)
fn applescript_note(chosen: &[Service], last: Option<&Report>, answered: bool) -> Option<String> {
    if !answered || !chosen.contains(&Service::AppleScript) {
        return None;
    }
    match last.map_or(State::Unknown, |r| state_of(r, Service::AppleScript)) {
        State::Unknown => Some(NO_SYSTEM_EVENTS.to_string()),
        State::NotAsked => Some(NO_APPLESCRIPT_QUESTION.to_string()),
        State::Allowed | State::NotAllowed => None,
    }
}

/// The things that are switched on in System Settings, not from a dialog, in
/// the order the walk takes them. Accessibility and Screen Recording: macOS
/// only adds the app to the list switched off (or shows nothing from a
/// background program). Full Disk Access: it has no dialog at all.
const SETTINGS_WALK: [Service; 3] = [
    Service::Accessibility,
    Service::ScreenRecording,
    Service::FullDiskAccess,
];

/// How often the walk asks the agent to read again, and how long each item
/// has.
pub const WALK_POLL_SECS: u64 = 2;
pub const WALK_ITEM_SECS: u64 = 180;

const WALK_INTRO: &str =
    "Now switch these on in System Settings, one at a time. Each one waits up to three minutes.";

fn walk_line(s: Service) -> String {
    match s {
        Service::FullDiskAccess => "Click + below the list in System Settings, then drag Vitruvian Desktop Relay from the \
             Finder window into it. If it's already listed, switch it on."
            .to_string(),
        _ => format!(
            "Switch on Vitruvian Desktop Relay under {}. If it isn't listed, click + and drag it in \
             from the Finder window.",
            pane_name(s)
        ),
    }
}

/// The guided walk through `items` (in the order of [`SETTINGS_WALK`], those
/// not allowed in `known`): one System Settings pane at a time, and the next
/// only once this one reads allowed or [`WALK_ITEM_SECS`] have passed. The
/// app is shown in the Finder with the first pane only.
///
/// It asks the agent to read again (a `SIGUSR1`, which reads in a fresh child
/// and does nothing else) every [`WALK_POLL_SECS`], and only a report read at
/// or after the last nudge (`checked_at`) counts as the answer, so a report
/// from before the person switched it on is never taken for one. The time
/// limit is on `mono` (a clock that does not jump or stop with the Mac's
/// clock), and one last read after it runs out comes before "isn't on yet".
/// A missing report (the agent restarting after Screen Recording is switched
/// on) is waited through.
#[allow(clippy::too_many_arguments)]
fn walk(
    items: &[Service],
    known: &Report,
    app: &Path,
    out: &mut dyn Write,
    opener: &dyn Opener,
    agent: &dyn AgentStatus,
    now: &dyn Fn() -> u64,
    mono: &dyn Fn() -> Duration,
    sleep: &dyn Fn(Duration),
    stop: &Stop,
) -> Result<()> {
    let w = |out: &mut dyn Write, s: &str| -> Result<()> {
        out.write_all(s.as_bytes())
            .and_then(|()| out.flush())
            .map_err(|e| format!("write to the terminal: {e}"))
    };
    let mut revealed = false;
    for s in SETTINGS_WALK
        .into_iter()
        .filter(|s| items.contains(s) && state_of(known, *s) != State::Allowed)
    {
        if !revealed {
            w(out, &format!("{WALK_INTRO}\n"))?;
        }
        opener.open_url(&s.settings_url());
        if !revealed {
            opener.reveal(app);
            revealed = true;
        }
        w(out, &format!("{}\n", walk_line(s)))?;
        let started = mono();
        // Whether it is running is not asked: a restarting agent comes back.
        let mut nudged = now();
        agent.nudge(nudged);
        loop {
            if (stop.code)().is_some() {
                return Err("interrupted".into());
            }
            sleep(Duration::from_secs(WALK_POLL_SECS));
            let fresh = agent.permissions(now()).filter(|r| r.checked_at >= nudged);
            if fresh.is_some_and(|r| state_of(&r, s) == State::Allowed) {
                w(out, &format!("{}: allowed\n", s.label()))?;
                break;
            }
            if mono().saturating_sub(started) >= Duration::from_secs(WALK_ITEM_SECS) {
                w(
                    out,
                    &format!(
                        "{} isn't on yet. Run vrelay permissions again any time.\n",
                        s.label()
                    ),
                )?;
                break;
            }
            nudged = now();
            agent.nudge(nudged);
        }
    }
    Ok(())
}

/// A report older than this is not taken for how things are now.
pub const REPORT_FRESH_SECS: u64 = 10;
/// How long `--ask` waits for the agent to take its request, and so how long
/// the setup window's wait is: a dialog never outlives it unless the agent
/// has already started asking.
pub const TAKE_SECS: u64 = WAIT_SECS;
/// The longest `--ask` waits once the agent is asking (the person may be
/// reading the dialog).
pub const ASKING_CAP_SECS: u64 = 600;

/// Exit code of `--report` and `--ask`: not running (or it stopped).
pub const EXIT_NOT_RUNNING: i32 = 1;
/// Exit code: not taken in time, or not answered in time.
pub const EXIT_TIMED_OUT: i32 = 2;
/// Exit code: the agent took the request and then lost it ([`LostWatch`]).
/// Asking again is safe.
pub const EXIT_LOST: i32 = 3;
/// Exit code: not a key `--ask` takes (or a missing or extra argument).
pub const EXIT_BAD_KEY: i32 = 64;
/// Exit code: a missing or extra argument to one of `vrelay permissions`'
/// modes (`--terminal`, `--probe`, `--report`, `--ask`). The same code as
/// [`EXIT_BAD_KEY`] (`EX_USAGE`).
pub const EXIT_USAGE: i32 = EXIT_BAD_KEY;
/// Exit code: `vrelay permissions` with an argument it doesn't know, as for
/// any other command's usage mistake.
pub const EXIT_UNKNOWN_ARGUMENT: i32 = 1;
/// Exit code: the request could not be written.
pub const EXIT_WRITE_FAILED: i32 = 74;
/// Exit code: "another permission request is waiting" (one that has not
/// expired is already in the file for the agent).
pub const EXIT_BUSY: i32 = 75;

const NOT_TAKEN: &str = "vrelay didn't take the request in time";
const NOT_ANSWERED: &str = "the macOS question wasn't answered";
const LOST: &str = "vrelay took the request but isn't asking (it may have restarted)";
const BUSY: &str = "another permission request is waiting";

/// Why `--report` or `--ask` failed: what to print on stderr and the exit
/// code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub code: i32,
    pub message: String,
}

impl Failure {
    fn new(code: i32, message: &str) -> Failure {
        Failure {
            code,
            message: message.to_string(),
        }
    }
}

/// What `vrelay permissions` was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// No arguments: the setup window, or the terminal flow where it can't open.
    Window,
    /// `--terminal`: the terminal flow.
    Terminal,
    /// `--probe` (hidden): read macOS once, for the agent.
    Probe,
    /// `--report` (hidden): the agent's latest report, for the setup window.
    Report,
    /// `--ask <key>` (hidden): have the agent ask about one permission.
    Ask(String),
}

/// Reads the arguments after `vrelay permissions`. A mode with an argument
/// too many, or `--ask` without its key, fails with [`EXIT_USAGE`]; an
/// argument it doesn't know fails with [`EXIT_UNKNOWN_ARGUMENT`].
pub fn parse_mode(args: &[String]) -> std::result::Result<Mode, Failure> {
    let usage = |code, text: &str| Failure::new(code, &format!("usage: {text}"));
    let Some((first, rest)) = args.split_first() else {
        return Ok(Mode::Window);
    };
    let only = |mode: Mode, text: &str| {
        if rest.is_empty() {
            Ok(mode)
        } else {
            Err(usage(EXIT_USAGE, text))
        }
    };
    match first.as_str() {
        "--terminal" => only(Mode::Terminal, "vrelay permissions [--terminal]"),
        "--probe" => only(Mode::Probe, "vrelay permissions --probe"),
        "--report" => only(Mode::Report, "vrelay permissions --report"),
        "--ask" => match rest {
            [key] => Ok(Mode::Ask(key.clone())),
            _ => Err(usage(EXIT_USAGE, "vrelay permissions --ask <permission>")),
        },
        _ => Err(usage(
            EXIT_UNKNOWN_ARGUMENT,
            "vrelay permissions [--terminal]",
        )),
    }
}

/// `--report`: [`report_json`]'s line, written to `out`. A reader that has
/// gone away (the setup window gave up and closed the pipe) is not an error
/// worth a panic: the line just isn't read.
pub fn print_report(
    agent: &dyn AgentStatus,
    now: &dyn Fn() -> u64,
    out: &mut dyn Write,
) -> std::result::Result<(), Failure> {
    let line = report_json(agent, now)?;
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
    Ok(())
}

/// `vrelay permissions --report` (for the setup window): asks the agent to
/// read the permissions again (so the next report is newer), then returns
/// the latest one at once as one line of JSON, without waiting for the new
/// read: the window gives up after two seconds.
///
/// `{"services":[{"service":"desktop_folder","status":"granted"}, …],
/// "responsible_path":"…"}`, all seven services, in the window's names
/// ([`Service::mac_permission_key`]) and words ([`StateWire`]). A report
/// older than [`REPORT_FRESH_SECS`], or none, says every service is
/// `unknown`; the path stays whenever there is a report. Fails when the
/// agent is not running.
pub fn report_json(
    agent: &dyn AgentStatus,
    now: &dyn Fn() -> u64,
) -> std::result::Result<String, Failure> {
    let not_running = || Failure::new(EXIT_NOT_RUNNING, NOT_RUNNING);
    if !agent.running(now()) {
        return Err(not_running());
    }
    if !agent.nudge(now()) {
        return Err(not_running());
    }
    let at = now();
    let latest = agent.permissions(at);
    let fresh = latest
        .as_ref()
        .filter(|r| at.saturating_sub(r.checked_at) <= REPORT_FRESH_SECS);
    let services: Vec<Value> = privacy::ALL
        .into_iter()
        .map(|s| {
            let state = fresh.map_or(State::Unknown, |r| state_of(r, s));
            json!({"service": s.mac_permission_key(), "status": state.wire()})
        })
        .collect();
    let mut body = json!({ "services": services });
    if let Some(path) = latest.as_ref().and_then(|r| r.responsible.as_deref()) {
        body["responsible_path"] = json!(path);
    }
    Ok(body.to_string())
}

/// The id in the request file, if it is a plain file that holds one.
fn request_id_on_disk(dir: &Path) -> Option<String> {
    let path = dir.join(REQUEST_FILE);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    let bytes = meta
        .file_type()
        .is_file()
        .then(|| std::fs::read(&path).ok())
        .flatten()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    v.get("id")?.as_str().map(str::to_string)
}

/// Whether a request still young enough for the agent to take waits in the
/// file (one the agent would drop unread, or a damaged file, does not count).
fn request_pending(dir: &Path, now: u64) -> bool {
    let path = dir.join(REQUEST_FILE);
    let Some(bytes) = std::fs::symlink_metadata(&path)
        .ok()
        .filter(|m| m.file_type().is_file())
        .and_then(|_| std::fs::read(&path).ok())
    else {
        return false;
    };
    let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
        return false;
    };
    let created = v.get("created_at").and_then(Value::as_u64);
    v.get("id").and_then(Value::as_str).is_some()
        && created.is_some_and(|c| now.saturating_sub(c) <= REQUEST_MAX_AGE_SECS)
}

/// Removes the request file if it still holds `id`. True if this call
/// removed it (so the agent has not taken it, and now never will).
pub(crate) fn withdraw_request(dir: &Path, id: &str) -> bool {
    let _lock = lock_removal(dir);
    request_id_on_disk(dir).as_deref() == Some(id)
        && std::fs::remove_file(dir.join(REQUEST_FILE)).is_ok()
}

/// The signal `vrelay permissions --ask` was stopped by (0: none), set by
/// [`catch_stop_signals`]'s handler.
static STOP_SIGNAL: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

extern "C" fn on_stop_signal(sig: libc::c_int) {
    // Only an atomic store: all a signal handler may safely do.
    STOP_SIGNAL.store(sig, std::sync::atomic::Ordering::SeqCst);
}

/// Has `SIGINT`, `SIGTERM` and `SIGHUP` set a flag ([`stop_exit_code`])
/// instead of ending the process, so `--ask` can take its request back
/// first. (`SIGKILL` cannot be caught: a command killed that way leaves its
/// request in the file for the agent, which drops it unread after
/// [`REQUEST_MAX_AGE_SECS`] if nothing takes it before then.)
pub fn catch_stop_signals() {
    for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: the handler only stores into an atomic.
        unsafe {
            libc::signal(
                sig,
                on_stop_signal as extern "C" fn(libc::c_int) as libc::sighandler_t,
            );
        }
    }
}

/// The exit code for a stop signal received since [`catch_stop_signals`]:
/// 128 plus its number (130 for `SIGINT`, 143 for `SIGTERM`, 129 for
/// `SIGHUP`).
pub fn stop_exit_code() -> Option<i32> {
    match STOP_SIGNAL.load(std::sync::atomic::Ordering::SeqCst) {
        0 => None,
        sig => Some(128 + sig),
    }
}

/// Forgets a stop signal and puts the default handlers back (for tests).
#[cfg(test)]
pub(crate) fn reset_stop_signals() {
    STOP_SIGNAL.store(0, std::sync::atomic::Ordering::SeqCst);
    for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: restoring the default action.
        unsafe {
            libc::signal(sig, libc::SIG_DFL);
        }
    }
}

/// How a command learns it was stopped: `catch` makes the stop signals set a
/// flag (instead of ending the process) and `code` reads it (the exit code,
/// see [`stop_exit_code`]). Tests give their own.
pub struct Stop<'a> {
    pub catch: &'a dyn Fn(),
    pub code: &'a dyn Fn() -> Option<i32>,
}

impl Stop<'static> {
    /// The real signals ([`catch_stop_signals`], [`stop_exit_code`]).
    pub fn system() -> Stop<'static> {
        Stop {
            catch: &catch_stop_signals,
            code: &stop_exit_code,
        }
    }

    /// Never stopped.
    pub fn never() -> Stop<'static> {
        Stop {
            catch: &|| {},
            code: &|| None,
        }
    }
}

/// Takes a request back from the file when dropped, if it still holds this
/// id: the way out of every early return and error after the request is
/// written. A request the agent took is not in the file (and is the agent's
/// from then on), and another command's has another id, so neither is
/// touched. [`Withdraw::keep`] leaves it be (the agent has answered).
struct Withdraw<'a> {
    dir: &'a Path,
    id: &'a str,
    armed: bool,
}

impl Withdraw<'_> {
    fn keep(&mut self) {
        self.armed = false;
    }
}

impl Drop for Withdraw<'_> {
    fn drop(&mut self) {
        if self.armed {
            withdraw_request(self.dir, self.id);
        }
    }
}

/// Whether what the agent is asking about (`a`) is request `id`, for `items`,
/// written at `created`. An older agent doesn't name the request; then it is
/// ours if it is about one of our items and began no earlier than our request,
/// give or take [`SINCE_SLACK_SECS`].
///
/// [`SINCE_SLACK_SECS`]: the agent notes the time, then takes the file, so its
/// time can be from just before the request was written.
pub(crate) fn is_asking(a: &AskingNow, id: &str, items: &[Service], created: u64) -> bool {
    match &a.id {
        Some(asking) => asking == id,
        None => {
            items.iter().any(|s| a.items.contains(s))
                && a.since.saturating_add(SINCE_SLACK_SECS) >= created
        }
    }
}

/// Notices a request the agent took and then lost: it restarted, it could not
/// start its asking thread, or it is a version that knows none of the items.
/// Nothing would ever answer such a request.
///
/// The agent removes the file and notes what it is asking under one lock,
/// which every report takes too ([`Asking`]). So a report begun after the file
/// was seen gone names the request, as being asked about or as handled, for as
/// long as the agent has it. The first such report that doesn't means it is
/// lost. Older reports say nothing, however late they land. "After" is told on
/// the clock that agent and command share ([`Report::began`]), not by the time
/// of day, which can be set back. An agent too old to say when its reports
/// began is never taken to have lost one.
#[derive(Default)]
pub(crate) struct LostWatch {
    /// None while the file still holds the request.
    gone: Option<Gone>,
}

struct Gone {
    /// When the file was first seen gone.
    at: Duration,
    /// Looks since then at which no report named the request.
    looks: u32,
}

/// How often [`LostWatch`] asks again for a report that hasn't come, in looks
/// (seconds).
const NUDGE_EVERY_LOOKS: u32 = 10;

impl LostWatch {
    /// Looks once; the waits call it every second. `on_disk`: the file still
    /// holds the request. `known`: `report` names it. `uptime`: read after
    /// `on_disk` was. While no report names it, this asks the agent for the
    /// next one, so a loss shows within seconds and not at the agent's own
    /// reads (once a minute).
    pub(crate) fn lost(
        &mut self,
        agent: &dyn AgentStatus,
        report: Option<&Report>,
        on_disk: bool,
        known: bool,
        now: u64,
        uptime: Duration,
    ) -> bool {
        if on_disk {
            self.gone = None;
            return false;
        }
        let gone = self.gone.get_or_insert(Gone {
            at: uptime,
            looks: 0,
        });
        if known {
            return false;
        }
        if report.and_then(|r| r.began).is_some_and(|b| b >= gone.at) {
            return true;
        }
        if gone.looks.is_multiple_of(NUDGE_EVERY_LOOKS) {
            agent.nudge(now);
        }
        gone.looks += 1;
        false
    }
}

/// `vrelay permissions --ask <key>` (for the setup window): has the agent
/// make macOS ask for one permission. Writes a one-item request, nudges, and
/// waits until a report names the request as handled. `key` is a
/// `MacPermission` name; Full Disk Access and Screen Recording are not
/// askable (no dialog exists for them) and are refused with the unknown ones.
/// Nothing is written for a refused key, or while another request that has not
/// expired waits ([`EXIT_BUSY`]; the check and the write are one atomic step,
/// see [`create_request`]).
///
/// The waits, on `mono` ([`crate::state::uptime`]): while the request is still in the file the agent
/// may be busy with another dialog, and the window's own wait is
/// [`TAKE_SECS`], so at that mark the request is withdrawn (removed, but only
/// if the file still holds this id) and the command fails, so no dialog
/// appears after the window has given up. If the withdrawal finds the file
/// gone, the agent took the request an instant ago and is asking about it
/// now, so the wait goes on as below (unless the report shows it asking about
/// something else, in which case ours was dropped, not taken). Once the agent
/// has taken the request and is asking about it (the report's `asking` names
/// it), the person may be reading the dialog, so it waits on, up to
/// [`ASKING_CAP_SECS`]. It fails with [`EXIT_NOT_RUNNING`] as soon as the
/// agent is gone, and with [`EXIT_LOST`] as soon as a report shows that the
/// agent no longer has the request it took ([`LostWatch`]).
///
/// `interrupted` says the command was stopped (its exit code, see
/// [`stop_exit_code`]): the request is withdrawn the same way and that code
/// is returned.
pub fn ask_one(
    dir: &Path,
    agent: &dyn AgentStatus,
    key: &str,
    now: &dyn Fn() -> u64,
    mono: &dyn Fn() -> Duration,
    sleep: &dyn Fn(Duration),
    interrupted: &dyn Fn() -> Option<i32>,
) -> std::result::Result<(), Failure> {
    let service = Service::from_mac_permission_key(key)
        .filter(|s| !matches!(s, Service::FullDiskAccess | Service::ScreenRecording))
        .ok_or_else(|| {
            Failure::new(
                EXIT_BAD_KEY,
                &format!(
                    "can't ask about \"{}\". Use desktop_folder, documents_folder, \
                     downloads_folder, automation or accessibility.",
                    key.chars().take(40).collect::<String>()
                ),
            )
        })?;
    if !agent.running(now()) {
        return Err(Failure::new(EXIT_NOT_RUNNING, NOT_RUNNING));
    }
    let created = now();
    let id = create_request(dir, &[service], created).map_err(|e| match e {
        CreateError::Busy => Failure::new(EXIT_BUSY, BUSY),
        CreateError::Failed(e) => Failure::new(
            EXIT_WRITE_FAILED,
            &format!(
                "couldn't write the request: {}",
                e.lines().next().unwrap_or("")
            ),
        ),
    })?;
    if !agent.nudge(now()) {
        withdraw_request(dir, &id);
        return Err(Failure::new(EXIT_NOT_RUNNING, NOT_RUNNING));
    }
    let ours = |a: &AskingNow| is_asking(a, &id, &[service], created);
    let started = mono();
    // Whether the agent was seen asking about this request.
    let mut asked = false;
    let mut watch = LostWatch::default();
    loop {
        if let Some(code) = interrupted() {
            withdraw_request(dir, &id);
            return Err(Failure::new(code, "interrupted"));
        }
        sleep(Duration::from_secs(1));
        if !agent.running(now()) {
            withdraw_request(dir, &id);
            return Err(Failure::new(EXIT_NOT_RUNNING, NOT_RUNNING));
        }
        let report = agent.permissions(now());
        if report.as_ref().is_some_and(|r| r.was_handled(&id)) {
            return Ok(());
        }
        let waited = mono().saturating_sub(started);
        let on_disk = request_id_on_disk(dir).as_deref() == Some(id.as_str());
        let asking = report.as_ref().and_then(|r| r.asking.as_ref());
        let asking_ours = asking.is_some_and(ours);
        if watch.lost(agent, report.as_ref(), on_disk, asking_ours, now(), mono()) {
            return Err(Failure::new(EXIT_LOST, LOST));
        }
        if !on_disk && asking_ours {
            asked = true;
        }
        if asked {
            if waited >= Duration::from_secs(ASKING_CAP_SECS) {
                return Err(Failure::new(EXIT_TIMED_OUT, NOT_ANSWERED));
            }
        } else if waited >= Duration::from_secs(TAKE_SECS) {
            // Not taken: take it back.
            if withdraw_request(dir, &id) {
                return Err(Failure::new(EXIT_TIMED_OUT, NOT_TAKEN));
            }
            // Someone else's dialog is up and ours is gone: dropped.
            if asking.is_some_and(|a| !ours(a)) {
                return Err(Failure::new(EXIT_TIMED_OUT, NOT_TAKEN));
            }
            // Gone, and nothing else is being asked: the agent took it just
            // now, so a dialog is (about to be) up. Wait for the answer.
            asked = true;
        }
    }
}

/// [`ask_one`] of the agent whose `status.json` is in `dir`, on the clocks
/// that [`run_with`] says.
pub fn ask_agent(dir: &Path, key: &str) -> std::result::Result<(), Failure> {
    ask_one(
        dir,
        &SystemStatus { dir },
        key,
        &crate::state::now_unix,
        &crate::state::uptime,
        &std::thread::sleep,
        &stop_exit_code,
    )
}

/// `vrelay permissions`, reading the agent's `status.json` in `cfg.dir`.
pub fn run(
    cfg: &Config,
    interactive: bool,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    opener: &dyn Opener,
    stop: &Stop,
) -> Result<()> {
    let agent = SystemStatus { dir: &cfg.dir };
    run_with(
        cfg,
        interactive,
        input,
        out,
        opener,
        &agent,
        &crate::state::now_unix,
        &crate::state::uptime,
        &std::thread::sleep,
        stop,
    )
}

/// [`run`] with the agent and the clocks given. `now` is the wall clock (it
/// stamps the request and the nudges, which reports are compared with); `mono`
/// is [`crate::state::uptime`], which the waits are timed on, so a clock change
/// or a Mac's sleep cannot cut one short or stretch it, and which says whether
/// a report is new ([`LostWatch`]).
#[allow(clippy::too_many_arguments)]
pub fn run_with(
    cfg: &Config,
    interactive: bool,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    opener: &dyn Opener,
    agent: &dyn AgentStatus,
    now: &dyn Fn() -> u64,
    mono: &dyn Fn() -> Duration,
    sleep: &dyn Fn(Duration),
    stop: &Stop,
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
    // Full Disk Access is switched on in System Settings, with the others
    // after the dialogs: nothing opens while the questions are asked.
    let mut full_disk_access = false;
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
    for (s, q) in OPTIONAL {
        if state_of(&current, s) == State::Allowed {
            continue;
        }
        offered = true;
        if !ask(input, out, &format!("{q} [y/N] "), false) {
            continue;
        }
        if s == Service::FullDiskAccess {
            full_disk_access = true;
        } else {
            chosen.push(s);
        }
    }
    if !offered {
        return w(out, "Nothing left to set up.\n");
    }
    // From here a stop (Ctrl-C, `kill`) is noticed by the waits below, which
    // take the request back first. (Not during the questions above: a prompt
    // waiting for a key must still end on Ctrl-C.)
    (stop.catch)();
    let mut settings: Vec<Service> = chosen.clone();
    if full_disk_access {
        settings.push(Service::FullDiskAccess);
    }
    if chosen.is_empty() {
        // Only Full Disk Access: no dialog to ask, straight to its pane.
        return walk(
            &settings,
            &current,
            &app_path(&cfg.home),
            out,
            opener,
            agent,
            now,
            mono,
            sleep,
            stop,
        );
    }

    let asked_at = now();
    let id = create_request(&cfg.dir, &chosen, asked_at).map_err(|e| match e {
        CreateError::Busy => format!("{BUSY}. Try again in a minute."),
        CreateError::Failed(e) => format!("couldn't write the request: {e}"),
    })?;
    // From here, whichever way this returns before the agent has answered, the
    // request is taken back if it is still in the file (the agent may be down,
    // busy with another dialog, or this stopped): a retry must not meet it
    // ("another permission request is waiting"), and the agent must not ask
    // unprompted later.
    let mut taken_back = Withdraw {
        dir: &cfg.dir,
        id: &id,
        armed: true,
    };
    if !agent.nudge(now()) {
        return Err(NOT_RUNNING.into());
    }
    w(
        out,
        "Answer the questions macOS shows on this Mac's screen.\n",
    )?;
    // Done once a report names this request: the agent read it after it
    // finished asking. (A report from the same second may predate that.)
    let mut last = None;
    let mut answered = false;
    let mut watch = LostWatch::default();
    let mut lost = false;
    let waiting_since = mono();
    while mono().saturating_sub(waiting_since) < Duration::from_secs(WAIT_SECS) {
        if (stop.code)().is_some() {
            return Err("interrupted".into());
        }
        sleep(Duration::from_secs(1));
        let Some(r) = agent.permissions(now()) else {
            continue;
        };
        answered = r.was_handled(&id);
        let on_disk = request_id_on_disk(&cfg.dir).as_deref() == Some(id.as_str());
        let asking = r
            .asking
            .as_ref()
            .is_some_and(|a| is_asking(a, &id, &chosen, asked_at));
        lost = watch.lost(agent, Some(&r), on_disk, answered || asking, now(), mono());
        last = Some(r);
        if answered || lost {
            break;
        }
    }
    if answered {
        taken_back.keep();
    } else {
        // Not answered in time: take it back now, not when the walk is over.
        // (If the agent took it and is asking, the file is gone and this
        // leaves the dialog to the agent.)
        drop(taken_back);
    }
    if let Some(r) = &last {
        w(out, &privacy::render(r))?;
    }
    if let Some(line) = applescript_note(&chosen, last.as_ref(), answered) {
        w(out, &format!("{line}\n"))?;
    }
    if !answered {
        let line = if lost { LOST_IN_TERMINAL } else { TIMED_OUT };
        w(out, &format!("{line}\n"))?;
    }
    walk(
        &settings,
        last.as_ref().unwrap_or(&current),
        &app_path(&cfg.home),
        out,
        opener,
        agent,
        now,
        mono,
        sleep,
        stop,
    )
}
