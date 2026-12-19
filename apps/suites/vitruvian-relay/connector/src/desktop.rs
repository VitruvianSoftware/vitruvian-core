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

//! Running a command in the person's desktop session.
//!
//! macOS refuses the login Keychain to a process that is not in a desktop
//! session (an SSH login, for example) with `errSecInteractionNotAllowed`,
//! even when the same user is logged in at the desktop and the Keychain is
//! unlocked. A job that launchd starts in the user's `gui/<uid>` domain can
//! use it. So when `vrelay login`, `logout` or `status` is refused for that
//! reason (see `relaunch.rs`), [`Desktop::relaunch`] runs the same command,
//! with the same arguments, as a one-off launchd job there, shows its output
//! as it arrives, and gives back its exit code.
//!
//! How the run knows the job is over: the job is a small `/bin/sh` wrapper
//! around vrelay ([`SCRIPT`]) that writes the exit code to a file, but the
//! file is only the fast path. A `RunAtLoad` job stays loaded after it
//! exits (`state = not running`, `last exit code = N` in `launchctl print`),
//! so launchd's own account of the job ([`parse_job_state`]) is what is
//! waited on, and an overall deadline ends a run that never finishes.
//!
//! How the job ends if the command that started it does not: the wrapper
//! watches that command's pid, and when it is gone stops vrelay, removes the
//! run's folder and boots itself out. Everything the run makes is in one
//! private folder under the state folder; a run that finds the folder of a
//! dead one (the wrapper was killed too) cleans it up.
//!
//! `launchctl` is behind [`Launchctl`], so tests never run the real one.

use std::ffi::OsString;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use crate::proc::output_within;
use crate::state::ensure_dir;
use crate::Result;

/// Set in the job's environment, so the vrelay it runs never relaunches
/// itself.
pub const MARKER_ENV: &str = "VRELAY_DESKTOP_SESSION";
/// The one-off job's label is this, a dot, and the run's token (the pid of
/// the command that started it, the time in nanoseconds, a counter).
pub const LABEL_PREFIX: &str = "dev.vitruvian.vrelay.oneoff";
/// The run's folder is this, a dash, and the same token.
const FOLDER_PREFIX: &str = "oneoff-";

/// What `launchctl print <target>` says about a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    /// launchd does not know it (`print` exits 113): booted out, or never loaded.
    Missing,
    /// Starting or running.
    Running,
    /// Over. `Some(code)` is its exit code (128 plus the signal, if a signal
    /// ended it); `None` that launchd says it ended but not how.
    Exited(Option<i32>),
    /// Could not be asked, or the answer is not understood.
    Unknown,
}

/// Reads the text of `launchctl print gui/<uid>/<label>`. Measured on
/// macOS 27.2: while it runs there is `state = running`, `pid = N` and
/// `last exit code = (never exited)`; once it has exited, which a job
/// without `KeepAlive` does and stays loaded, `state = not running` and
/// `last exit code = 7`. A job that was killed may say `last terminating
/// signal = Terminated: 15` instead of a code. Anything about an ended job
/// that is not a number is `Exited(None)`, a failure, never a success.
pub fn parse_job_state(print: &str) -> JobState {
    let field = |name: &str| {
        print
            .lines()
            .find_map(|l| l.trim().strip_prefix(name))
            .map(str::trim)
    };
    match field("state = ") {
        None => JobState::Unknown,
        Some("running") => JobState::Running,
        Some(_) => {
            if let Some(code) = field("last exit code = ") {
                if let Ok(n) = code.parse::<i32>() {
                    return JobState::Exited(Some(n));
                }
            }
            // No number: killed by a signal, not started yet, or not understood.
            if let Some(sig) = field("last terminating signal = ") {
                let n = sig
                    .rsplit(|c: char| !c.is_ascii_digit())
                    .find(|d| !d.is_empty())
                    .and_then(|d| d.parse::<i32>().ok());
                return JobState::Exited(n.map(|n| 128 + n));
            }
            match field("last exit code = ") {
                Some(c) if c.contains("never exited") => JobState::Running,
                _ => JobState::Exited(None),
            }
        }
    }
}

/// The part of launchd this module uses. [`SystemLaunchctl`] is the real one.
pub trait Launchctl {
    /// Whether someone is logged in at the desktop: `launchctl print gui/<uid>`
    /// succeeds.
    fn has_gui_session(&self, uid: u32) -> bool;
    /// `launchctl bootstrap <domain> <plist>`.
    fn bootstrap(&self, domain: &str, plist: &Path) -> Result<()>;
    /// `launchctl bootout <target>` (`gui/<uid>/<label>`).
    fn bootout(&self, target: &str) -> Result<()>;
    /// What `launchctl print <target>` says about the job.
    fn job_state(&self, target: &str) -> JobState;
}

/// The real `/bin/launchctl`. Every call has a time limit.
pub struct SystemLaunchctl;

const LAUNCHCTL: &str = "/bin/launchctl";
const CALL_LIMIT: Duration = Duration::from_secs(20);
/// `launchctl print`'s exit status for a service launchd does not know.
const PRINT_NOT_FOUND: i32 = 113;

impl SystemLaunchctl {
    fn run(args: &[&str]) -> std::io::Result<Option<std::process::Output>> {
        output_within(
            std::process::Command::new(LAUNCHCTL).args(args),
            CALL_LIMIT,
            1 << 20,
        )
    }

    fn checked(what: &str, args: &[&str]) -> Result<()> {
        match Self::run(args) {
            Err(e) => Err(format!("run launchctl: {e}")),
            Ok(None) => Err(format!("{what} did not answer within {CALL_LIMIT:?}")),
            Ok(Some(o)) if o.status.success() => Ok(()),
            Ok(Some(o)) => {
                let said = String::from_utf8_lossy(&o.stderr);
                let said = said.trim();
                Err(if said.is_empty() {
                    format!("{what} failed ({})", o.status)
                } else {
                    format!("{what} failed ({}): {said}", o.status)
                })
            }
        }
    }
}

impl Launchctl for SystemLaunchctl {
    fn has_gui_session(&self, uid: u32) -> bool {
        matches!(Self::run(&["print", &format!("gui/{uid}")]), Ok(Some(o)) if o.status.success())
    }

    fn bootstrap(&self, domain: &str, plist: &Path) -> Result<()> {
        Self::checked(
            "launchctl bootstrap",
            &["bootstrap", domain, &plist.display().to_string()],
        )
    }

    fn bootout(&self, target: &str) -> Result<()> {
        Self::checked("launchctl bootout", &["bootout", target])
    }

    fn job_state(&self, target: &str) -> JobState {
        match Self::run(&["print", target]) {
            Ok(Some(o)) if o.status.success() => {
                parse_job_state(&String::from_utf8_lossy(&o.stdout))
            }
            Ok(Some(o)) if o.status.code() == Some(PRINT_NOT_FOUND) => JobState::Missing,
            _ => JobState::Unknown,
        }
    }
}

/// What the job runs, as `sh -c`: its positional parameters are the job's
/// name (`$0`), then the exit-code file, the pid of the command that started
/// it, `launchctl`, the job's target, its folder, and finally the command to
/// run (vrelay and its arguments, passed as they are, never through the
/// shell's parsing).
///
/// It runs the command in the background and waits for it. A ticker (a
/// background subshell) polls the starting command's pid every second and,
/// once it is gone, signals the wrapper with USR1. launchd's SIGTERM (a
/// `bootout`), SIGHUP and SIGINT stop the command, too.
///
/// - Normal end, starting command still there: the exit code is written to
///   the file (whole, then renamed, so a reader never sees half of it), and
///   the wrapper exits with it.
/// - The starting command is gone (killed, a dropped connection), whether
///   noticed by the ticker or only after the command ended: the command is
///   stopped first and waited for, then the run's folder is removed (nothing
///   of ours writes to it any more), and last the wrapper replaces itself
///   with `launchctl bootout`, which ends the job.
///
/// The ticker is stopped with SIGKILL, not SIGTERM. A background subshell
/// starts with the wrapper's own TERM trap and drops it only a moment later;
/// a SIGTERM that lands in that moment runs the trap instead of ending the
/// ticker, and the ticker then polls a starting command that is still there,
/// so the wrapper waited for it forever. dash, Linux's `/bin/sh`, did that in
/// 9 of 6,000 runs of a command that ends at once, and 0 of 8,000 with SIGKILL
/// (#6976); the Mac's `/bin/sh` did not in 3,000, but nothing promises it
/// never will. SIGKILL cannot be trapped.
const SCRIPT: &str = r#"exitfile=$1; outer=$2; launchctl=$3; target=$4; dir=$5; shift 5
me=$$
orphaned=
child=
trap 'orphaned=1; kill "$child" 2>/dev/null' USR1
trap 'kill "$child" 2>/dev/null' TERM HUP INT
"$@" &
child=$!
( while kill -0 "$outer" 2>/dev/null; do /bin/sleep 1; done; kill -USR1 "$me" 2>/dev/null ) &
ticker=$!
wait "$child"
status=$?
wait "$child" 2>/dev/null
again=$?
[ "$again" -ne 127 ] && status=$again
{ kill -KILL "$ticker"; wait "$ticker"; } 2>/dev/null
if [ -n "$orphaned" ] || ! kill -0 "$outer" 2>/dev/null; then
  /bin/rm -rf "$dir"
  exec "$launchctl" bootout "$target"
fi
{ echo "$status" > "$exitfile.tmp"; } 2>/dev/null && /bin/mv "$exitfile.tmp" "$exitfile" 2>/dev/null
exit "$status"
"#;

fn xml_escape(s: &str) -> Result<String> {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#13;"),
            '\t' | '\n' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {
                return Err(format!(
                    "an argument or setting has a character a launchd job cannot carry ({:?})",
                    c
                ))
            }
            c => out.push(c),
        }
    }
    Ok(out)
}

/// Everything a one-off job is made of.
struct JobSpec<'a> {
    label: &'a str,
    /// `gui/<uid>/<label>`.
    target: &'a str,
    folder: &'a Path,
    exit_file: &'a Path,
    out_log: &'a Path,
    err_log: &'a Path,
    /// The pid of the command that starts the job.
    outer_pid: u32,
    launchctl: &'a str,
    exe: &'a Path,
    args: &'a [String],
    env: &'a [(String, String)],
    /// The folder the command was started in, which a relative path in an
    /// argument means (launchd would start the job in `/`).
    cwd: Option<&'a Path>,
}

fn path_str(p: &Path) -> Result<&str> {
    p.to_str()
        .ok_or_else(|| format!("{} is not a UTF-8 path", p.display()))
}

/// The job's launchd plist (XML): `ProgramArguments` is the wrapper
/// ([`SCRIPT`]) followed by vrelay and the arguments exactly as given.
fn job_plist(j: &JobSpec) -> Result<String> {
    let mut argv: Vec<String> = vec![
        "/bin/sh".into(),
        "-c".into(),
        SCRIPT.into(),
        "vrelay-desktop-job".into(),
        path_str(j.exit_file)?.into(),
        j.outer_pid.to_string(),
        j.launchctl.into(),
        j.target.into(),
        path_str(j.folder)?.into(),
        path_str(j.exe)?.into(),
    ];
    argv.extend(j.args.iter().cloned());
    let mut x = String::new();
    x.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n",
    );
    x.push_str(&format!(
        "  <key>Label</key>\n  <string>{}</string>\n",
        xml_escape(j.label)?
    ));
    x.push_str("  <key>ProgramArguments</key>\n  <array>\n");
    for a in &argv {
        x.push_str(&format!("    <string>{}</string>\n", xml_escape(a)?));
    }
    x.push_str("  </array>\n  <key>EnvironmentVariables</key>\n  <dict>\n");
    for (k, v) in j.env {
        x.push_str(&format!(
            "    <key>{}</key>\n    <string>{}</string>\n",
            xml_escape(k)?,
            xml_escape(v)?
        ));
    }
    x.push_str("  </dict>\n  <key>RunAtLoad</key>\n  <true/>\n");
    if let Some(cwd) = j.cwd {
        x.push_str(&format!(
            "  <key>WorkingDirectory</key>\n  <string>{}</string>\n",
            xml_escape(path_str(cwd)?)?
        ));
    }
    x.push_str(&format!(
        "  <key>StandardOutPath</key>\n  <string>{}</string>\n  \
         <key>StandardErrorPath</key>\n  <string>{}</string>\n",
        xml_escape(path_str(j.out_log)?)?,
        xml_escape(path_str(j.err_log)?)?
    ));
    x.push_str("</dict>\n</plist>\n");
    Ok(x)
}

/// What [`Desktop::relaunch`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Relaunch {
    /// This process is the job: nothing was started.
    Inside,
    /// The command ran in the desktop session and ended with this exit code;
    /// its output has been shown. The caller exits with it.
    Exit(i32),
    /// It could not be run there (nobody is logged in at the desktop, launchd
    /// refused it, it ran out of time); the message says why.
    Unavailable(String),
}

/// The last signal the command was sent (SIGINT, SIGTERM or SIGHUP), once
/// [`watch_signals`] is on.
static SIGNAL: AtomicI32 = AtomicI32::new(0);

extern "C" fn on_signal(sig: libc::c_int) {
    SIGNAL.store(sig, Ordering::SeqCst);
}

/// From now on SIGINT, SIGTERM and SIGHUP set a flag instead of ending the
/// process, so a run in the desktop session can stop its job first.
pub fn watch_signals() {
    for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: the handler only stores into an atomic.
        unsafe {
            libc::signal(
                sig,
                on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t,
            );
        }
    }
}

/// Whether the value of [`MARKER_ENV`] says this vrelay is the one a
/// one-off job runs.
pub fn is_inside(marker: Option<&str>) -> bool {
    marker.is_some_and(|v| !v.trim().is_empty() && v.trim() != "0")
}

/// `path` as an absolute path: a relative one is taken from `cwd`.
fn absolute(path: &str, cwd: Option<&Path>) -> String {
    let p = Path::new(path);
    match cwd {
        Some(cwd) if !path.is_empty() && p.is_relative() => cwd.join(p).display().to_string(),
        _ => path.to_string(),
    }
}

/// What the job needs of this process's environment: `HOME` and the
/// `VRELAY_*` settings (not [`MARKER_ENV`], which is set last, to `1`). A
/// variable that is not UTF-8 cannot go in a plist and is left out. The
/// ones that name a folder are made absolute: the job does not start in this
/// process's folder.
pub fn forwarded_env(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
    cwd: Option<&Path>,
) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = vars
        .into_iter()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .filter(|(k, _)| (k == "HOME" || k.starts_with("VRELAY_")) && k != MARKER_ENV)
        .map(|(k, v)| match k.as_str() {
            "HOME" | "VRELAY_HOME" | "VRELAY_LOG_DIR" => {
                let v = absolute(&v, cwd);
                (k, v)
            }
            _ => (k, v),
        })
        .collect();
    env.sort();
    env.push((MARKER_ENV.into(), "1".into()));
    env
}

/// How long a run may take before it is stopped.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// `login` waits for the person to approve a code, which expires: this
    /// long if it does not print when, else that long (and [`Limits::grace`]).
    pub login: Duration,
    /// Every other command.
    pub other: Duration,
    pub grace: Duration,
    /// After booting a job out: how long to wait for launchd to let go of it
    /// before its folder is removed anyway.
    pub unload: Duration,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            login: Duration::from_secs(10 * 60),
            other: Duration::from_secs(60),
            grace: Duration::from_secs(30),
            unload: Duration::from_secs(5),
        }
    }
}

/// `(expires in 5 minutes)` or `(expires in 40 seconds)`, as `login` prints
/// it (`auth::describe_expiry`: minutes rounded up, so never less than the
/// time left).
pub fn parse_expiry(text: &str) -> Option<Duration> {
    let rest = &text[text.find("(expires in ")? + "(expires in ".len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let n = digits.parse::<u64>().ok()?;
    let unit = &rest[digits.len()..];
    if unit.starts_with(" minute") {
        Some(Duration::from_secs(n.saturating_mul(60)))
    } else if unit.starts_with(" second") {
        Some(Duration::from_secs(n))
    } else {
        None
    }
}

/// Cuts `s` down to about its last `keep` bytes, starting on a character
/// boundary (a cut inside a multi-byte character would panic).
fn keep_tail(s: &mut String, keep: usize) {
    let mut cut = s.len().saturating_sub(keep);
    while !s.is_char_boundary(cut) {
        cut += 1;
    }
    s.drain(..cut);
}

/// How to run a command in the desktop session, and whether this process is
/// already there.
pub struct Desktop<'a> {
    pub launchctl: &'a dyn Launchctl,
    pub uid: u32,
    /// The pid the job watches for (this process).
    pub pid: u32,
    /// vrelay as running now, and the arguments it was given (after its name).
    pub exe: PathBuf,
    pub args: Vec<String>,
    /// The job's environment, [`MARKER_ENV`] among it.
    pub env: Vec<(String, String)>,
    /// The state folder (absolute): the run's private folder is made in it.
    pub state_dir: PathBuf,
    /// Where this process was started.
    pub cwd: Option<PathBuf>,
    /// This process is itself the job: never relaunch.
    pub inside: bool,
    pub signal: &'a AtomicI32,
    /// Run just before the job starts (the real one starts [`watch_signals`]).
    pub before_launch: fn(),
    /// How often the job's output and exit file are looked at.
    pub poll: Duration,
    /// How often launchd is asked how the job is doing.
    pub check: Duration,
    pub limits: Limits,
    /// Whether a process exists (for finding the leftovers of a dead run).
    pub pid_alive: fn(u32) -> bool,
}

fn process_exists(pid: u32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    let found = unsafe { libc::kill(pid as i32, 0) } == 0;
    found || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

impl<'a> Desktop<'a> {
    /// For the current process: `vrelay` with the arguments it was started
    /// with, and what it needs of its environment.
    pub fn system(launchctl: &'a dyn Launchctl, state_dir: &Path) -> Result<Desktop<'a>> {
        Ok(Desktop::from_process(
            launchctl,
            // SAFETY: getuid cannot fail.
            unsafe { libc::getuid() },
            std::process::id(),
            std::env::current_exe().map_err(|e| format!("find vrelay's own path: {e}"))?,
            std::env::args().skip(1).collect(),
            std::env::vars_os(),
            std::env::var(MARKER_ENV).ok().as_deref(),
            std::env::current_dir().ok(),
            state_dir,
        ))
    }

    /// [`Desktop::system`] with what it reads from the process given.
    #[allow(clippy::too_many_arguments)]
    pub fn from_process(
        launchctl: &'a dyn Launchctl,
        uid: u32,
        pid: u32,
        exe: PathBuf,
        args: Vec<String>,
        vars: impl IntoIterator<Item = (OsString, OsString)>,
        marker: Option<&str>,
        cwd: Option<PathBuf>,
        state_dir: &Path,
    ) -> Desktop<'a> {
        let state_dir = if state_dir.is_relative() {
            cwd.as_ref()
                .map_or(state_dir.to_path_buf(), |c| c.join(state_dir))
        } else {
            state_dir.to_path_buf()
        };
        Desktop {
            launchctl,
            uid,
            pid,
            exe,
            args,
            env: forwarded_env(vars, cwd.as_deref()),
            state_dir,
            cwd,
            inside: is_inside(marker),
            signal: &SIGNAL,
            before_launch: watch_signals,
            poll: Duration::from_millis(100),
            check: Duration::from_secs(1),
            limits: Limits::default(),
            pid_alive: process_exists,
        }
    }

    /// Runs `command` (`login`, `logout`, `status`) in the desktop session,
    /// with `out` and `err` getting its output as it comes.
    pub fn relaunch(&self, command: &str, out: &mut dyn Write, err: &mut dyn Write) -> Relaunch {
        if self.inside {
            return Relaunch::Inside;
        }
        if !self.launchctl.has_gui_session(self.uid) {
            return Relaunch::Unavailable(format!(
                "nobody is logged in at this Mac's desktop, and this session can't use the \
                 login Keychain (an SSH session, or a locked Keychain). Log in at the Mac \
                 (or with Screen Sharing), then run `vrelay {command}` again."
            ));
        }
        let _ = writeln!(
            err,
            "This session can't use the login Keychain, so vrelay is running `{command}` in \
             your desktop session."
        );
        match self.run_job(command, out, err) {
            Ok(code) => Relaunch::Exit(code),
            Err(e) => Relaunch::Unavailable(format!(
                "could not run `{command}` in your desktop session: {e}"
            )),
        }
    }

    /// Makes the run's private folder, new and mode 0700 (a folder that
    /// exists already is never used), and returns it with the run's token.
    fn make_folder(&self) -> Result<(PathBuf, String)> {
        use std::os::unix::fs::DirBuilderExt;
        ensure_dir(&self.state_dir)?;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        for attempt in 0..100u32 {
            let token = format!("{}-{nanos}-{attempt}", self.pid);
            let path = self.state_dir.join(format!("{FOLDER_PREFIX}{token}"));
            match std::fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok((path, token)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("create {}: {e}", path.display())),
            }
        }
        Err(format!(
            "could not make a new folder in {}",
            self.state_dir.display()
        ))
    }

    /// Cleans up after runs that died without doing it themselves (their
    /// wrapper killed too): the folder of one whose command is gone, and its
    /// job if launchd still has it.
    fn sweep_dead_runs(&self) {
        let Ok(entries) = std::fs::read_dir(&self.state_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(token) = name.strip_prefix(FOLDER_PREFIX) else {
                continue;
            };
            let Some(pid) = token.split('-').next().and_then(|p| p.parse::<u32>().ok()) else {
                continue;
            };
            if pid == self.pid || (self.pid_alive)(pid) {
                continue;
            }
            let target = format!("gui/{}/{LABEL_PREFIX}.{token}", self.uid);
            if self.launchctl.job_state(&target) != JobState::Missing {
                let _ = self.launchctl.bootout(&target);
            }
            let _ = remove_folder(&entry.path(), |p| std::fs::remove_dir_all(p));
        }
    }

    fn run_job(&self, command: &str, out: &mut dyn Write, err: &mut dyn Write) -> Result<i32> {
        let domain = format!("gui/{}", self.uid);
        let (folder, token) = {
            ensure_dir(&self.state_dir)?;
            self.sweep_dead_runs();
            self.make_folder()?
        };
        let label = format!("{LABEL_PREFIX}.{token}");
        let target = format!("{domain}/{label}");
        // Boots the job out (once it is loaded), waits for launchd to let go
        // of it, and removes the folder, on every way out of here.
        let mut job = Running {
            desktop: self,
            target: &target,
            folder: &folder,
            loaded: false,
        };
        let exit_file = folder.join("exit");
        let out_log = folder.join("out.log");
        let err_log = folder.join("err.log");
        let plist = folder.join("job.plist");
        for f in [&out_log, &err_log] {
            create_new_private(f, b"")?;
        }
        let body = job_plist(&JobSpec {
            label: &label,
            target: &target,
            folder: &folder,
            exit_file: &exit_file,
            out_log: &out_log,
            err_log: &err_log,
            outer_pid: self.pid,
            launchctl: LAUNCHCTL,
            exe: &self.exe,
            args: &self.args,
            env: &self.env,
            cwd: self.cwd.as_deref().filter(|c| c.is_dir()),
        })?;
        create_new_private(&plist, body.as_bytes())?;
        (self.before_launch)();
        job.loaded = true;
        if let Err(e) = self.launchctl.bootstrap(&domain, &plist) {
            job.loaded = false;
            return Err(e);
        }
        let started = Instant::now();
        let mut limit = if command == "login" {
            self.limits.login
        } else {
            self.limits.other
        };
        let mut deadline = started + limit;
        let mut seen = String::new();
        let mut tails = [Tail::new(&out_log), Tail::new(&err_log)];
        let mut checks = 0u32;
        let every = (self.check.as_millis() / self.poll.as_millis().max(1)).max(1) as u32;
        loop {
            tails[0].drain(out)?;
            let shown = tails[1].drain(err)?;
            if command == "login" && !shown.is_empty() {
                // The code login prints expires; wait that long, no longer.
                seen.push_str(&String::from_utf8_lossy(&shown));
                if let Some(expires) = parse_expiry(&seen) {
                    // From now: the code was made just before it was shown, so
                    // this is the real time left, and the grace is margin.
                    deadline = Instant::now() + expires + self.limits.grace;
                    limit = deadline.saturating_duration_since(started);
                    seen.clear();
                }
                if seen.len() > 4096 {
                    keep_tail(&mut seen, 1024);
                }
            }
            let sig = self.signal.load(Ordering::SeqCst);
            if sig != 0 {
                return Ok(128 + sig);
            }
            if let Some(code) = read_exit(&exit_file) {
                tails[0].drain(out)?;
                tails[1].drain(err)?;
                return Ok(code);
            }
            checks += 1;
            if checks.is_multiple_of(every) {
                let state = self.launchctl.job_state(&target);
                if matches!(state, JobState::Exited(_) | JobState::Missing) {
                    tails[0].drain(out)?;
                    tails[1].drain(err)?;
                    // The exit file is the wrapper's own word, if it got to say it.
                    return match (read_exit(&exit_file), state) {
                        (Some(code), _) => Ok(code),
                        (None, JobState::Exited(Some(code))) => Ok(code),
                        (None, JobState::Exited(None)) => {
                            Err("the job ended and launchd did not say how".into())
                        }
                        (None, _) => Err("the job is gone and did not say how it ended".into()),
                    };
                }
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "it did not finish within {} and was stopped",
                    describe_duration(limit)
                ));
            }
            std::thread::sleep(self.poll);
        }
    }
}

fn describe_duration(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 120 && s.is_multiple_of(60) {
        format!("{} minutes", s / 60)
    } else {
        format!("{s} seconds")
    }
}

/// The job as far as it has got; dropping it boots the job out (if it was
/// loaded), waits for launchd to let go of it, and removes its folder.
struct Running<'a, 'b> {
    desktop: &'b Desktop<'a>,
    target: &'b str,
    folder: &'b Path,
    loaded: bool,
}

impl Drop for Running<'_, '_> {
    fn drop(&mut self) {
        let d = self.desktop;
        if self.loaded {
            if let Err(e) = d.launchctl.bootout(self.target) {
                eprintln!("vrelay: could not stop the job {}: {e}", self.target);
            }
            // Until launchd has let go, the job (its dying shell) may still
            // write into the folder, and the removal would race it.
            let end = Instant::now() + d.limits.unload;
            while d.launchctl.job_state(self.target) != JobState::Missing && Instant::now() < end {
                std::thread::sleep(d.poll.min(Duration::from_millis(100)));
            }
        }
        if let Err(e) = remove_folder(self.folder, |p| std::fs::remove_dir_all(p)) {
            eprintln!("vrelay: could not remove {}: {e}", self.folder.display());
        }
    }
}

/// Removes `folder`; if that fails (a late write into it, say), once more.
/// A folder that is already gone is fine.
fn remove_folder(
    folder: &Path,
    remove: impl Fn(&Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let tried = |r: std::io::Result<()>| match r {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    match tried(remove(folder)) {
        Ok(()) => Ok(()),
        Err(_) => {
            std::thread::sleep(Duration::from_millis(100));
            tried(remove(folder))
        }
    }
}

fn create_new_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("create {}: {e}", path.display()))?;
    f.write_all(bytes)
        .map_err(|e| format!("write {}: {e}", path.display()))
}

fn read_exit(path: &Path) -> Option<i32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Follows a growing file, passing on what was added since the last look.
struct Tail {
    path: PathBuf,
    offset: u64,
}

impl Tail {
    fn new(path: &Path) -> Tail {
        Tail {
            path: path.to_path_buf(),
            offset: 0,
        }
    }

    /// Writes what is new to `to` and returns it. An error only if `to` does
    /// not take it (the terminal went away): there is no one to show the job
    /// to, so the run stops, and the job with it.
    fn drain(&mut self, to: &mut dyn Write) -> Result<Vec<u8>> {
        let Ok(mut f) = std::fs::File::open(&self.path) else {
            return Ok(Vec::new());
        };
        if f.seek(SeekFrom::Start(self.offset)).is_err() {
            return Ok(Vec::new());
        }
        let mut buf = Vec::new();
        if f.read_to_end(&mut buf).is_err() || buf.is_empty() {
            return Ok(Vec::new());
        }
        self.offset += buf.len() as u64;
        to.write_all(&buf)
            .and_then(|()| to.flush())
            .map_err(|e| format!("the output could not be shown ({e})"))?;
        Ok(buf)
    }
}

#[cfg(test)]
#[path = "desktop_tests.rs"]
pub(crate) mod tests;
