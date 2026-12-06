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
//! reason, [`Desktop::step`] runs the same command, with the same arguments,
//! as a one-off launchd job there, shows its output as it arrives, and
//! exits with its exit code.
//!
//! The job is a small `/bin/sh` wrapper around vrelay (see [`SCRIPT`]): it
//! writes the exit code to a file, and stops vrelay and removes the job if
//! the command that started it is killed (SIGKILL cannot be caught, so the
//! job watches for it). Everything the run makes (plist, logs, exit file) is
//! in one private folder under the state folder, and goes when the run ends:
//! also on Ctrl-C, SIGTERM and SIGHUP.
//!
//! `launchctl` is behind [`Launchctl`], so tests never run the real one.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;

use crate::secrets;
use crate::state::ensure_dir;
use crate::Result;

/// Set in the job's environment, so the vrelay it runs never relaunches
/// itself.
pub const MARKER_ENV: &str = "VRELAY_DESKTOP_SESSION";
/// The one-off job's label is this, a dot, and the pid of the command that
/// started it.
pub const LABEL_PREFIX: &str = "dev.vitruvian.vrelay.oneoff";

/// The part of launchd this module uses. [`SystemLaunchctl`] is the real one.
pub trait Launchctl {
    /// Whether someone is logged in at the desktop: `launchctl print gui/<uid>`
    /// succeeds.
    fn has_gui_session(&self, uid: u32) -> bool;
    /// `launchctl bootstrap <domain> <plist>`.
    fn bootstrap(&self, domain: &str, plist: &Path) -> Result<()>;
    /// `launchctl bootout <target>` (`gui/<uid>/<label>`).
    fn bootout(&self, target: &str) -> Result<()>;
    /// Whether `launchctl print <target>` finds the job.
    fn is_loaded(&self, target: &str) -> bool;
}

/// The real `/bin/launchctl`.
pub struct SystemLaunchctl;

impl SystemLaunchctl {
    fn run(args: &[&str]) -> std::io::Result<std::process::Output> {
        std::process::Command::new(LAUNCHCTL)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
    }

    fn failure(what: &str, o: &std::process::Output) -> String {
        let said = String::from_utf8_lossy(&o.stderr);
        let said = said.trim();
        if said.is_empty() {
            format!("{what} failed ({})", o.status)
        } else {
            format!("{what} failed ({}): {said}", o.status)
        }
    }
}

const LAUNCHCTL: &str = "/bin/launchctl";

impl Launchctl for SystemLaunchctl {
    fn has_gui_session(&self, uid: u32) -> bool {
        Self::run(&["print", &format!("gui/{uid}")]).is_ok_and(|o| o.status.success())
    }

    fn bootstrap(&self, domain: &str, plist: &Path) -> Result<()> {
        let o = Self::run(&["bootstrap", domain, &plist.display().to_string()])
            .map_err(|e| format!("run launchctl: {e}"))?;
        if o.status.success() {
            Ok(())
        } else {
            Err(Self::failure("launchctl bootstrap", &o))
        }
    }

    fn bootout(&self, target: &str) -> Result<()> {
        let o = Self::run(&["bootout", target]).map_err(|e| format!("run launchctl: {e}"))?;
        if o.status.success() {
            Ok(())
        } else {
            Err(Self::failure("launchctl bootout", &o))
        }
    }

    fn is_loaded(&self, target: &str) -> bool {
        Self::run(&["print", target]).is_ok_and(|o| o.status.success())
    }
}

/// What the job runs, as `sh -c`: its positional parameters are the job's
/// name (`$0`), then the exit-code file, the pid of the command that
/// started it, `launchctl`, the job's target, its folder, and finally the
/// command to run (vrelay and its arguments, passed as they are, never
/// through the shell's parsing).
///
/// It runs the command, and writes the exit code to the file (written whole
/// and renamed, so a reader never sees half of it). A second, background
/// watcher waits for the starting command to disappear (killed, say): then
/// it removes the folder, boots the job out, and stops the command.
const SCRIPT: &str = r#"exitfile=$1; outer=$2; launchctl=$3; target=$4; dir=$5; shift 5
"$@" &
child=$!
(
  while kill -0 "$outer" 2>/dev/null; do /bin/sleep 1; done
  /bin/rm -rf "$dir"
  "$launchctl" bootout "$target"
  kill "$child" 2>/dev/null
) &
watcher=$!
wait "$child"
status=$?
{ kill "$watcher"; wait "$watcher"; } 2>/dev/null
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
    x.push_str(&format!(
        "  <key>StandardOutPath</key>\n  <string>{}</string>\n  \
         <key>StandardErrorPath</key>\n  <string>{}</string>\n",
        xml_escape(path_str(j.out_log)?)?,
        xml_escape(path_str(j.err_log)?)?
    ));
    x.push_str("</dict>\n</plist>\n");
    Ok(x)
}

/// What [`Desktop::step`] did with a result.
#[derive(Debug)]
pub enum Step<T> {
    /// Nothing to relaunch: the result as it was.
    Done(Result<T>),
    /// The command ran in the desktop session and ended with this exit code;
    /// its output has been shown. The caller exits with it.
    Relaunched(i32),
    /// The Keychain refused this session and the command could not be run
    /// in the desktop session; the message says why.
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
    /// The state folder: the run's private folder is made in it.
    pub state_dir: PathBuf,
    /// This process is itself the job: never relaunch.
    pub inside: bool,
    pub signal: &'a AtomicI32,
    /// Run just before the job starts (the real one starts [`watch_signals`]).
    pub before_launch: fn(),
    /// How often the job's output and exit are looked at.
    pub poll: Duration,
}

impl<'a> Desktop<'a> {
    /// The real thing, for the current process: `vrelay` with the arguments it
    /// was started with, and what it needs of its environment (`HOME`, and the
    /// `VRELAY_*` settings).
    pub fn system(launchctl: &'a dyn Launchctl, state_dir: &Path) -> Result<Desktop<'a>> {
        let mut env: Vec<(String, String)> = std::env::vars()
            .filter(|(k, _)| (k == "HOME" || k.starts_with("VRELAY_")) && k != MARKER_ENV)
            .collect();
        env.sort();
        env.push((MARKER_ENV.into(), "1".into()));
        Ok(Desktop {
            launchctl,
            // SAFETY: getuid cannot fail.
            uid: unsafe { libc::getuid() },
            pid: std::process::id(),
            exe: std::env::current_exe().map_err(|e| format!("find vrelay's own path: {e}"))?,
            args: std::env::args().skip(1).collect(),
            env,
            state_dir: state_dir.to_path_buf(),
            inside: is_inside(std::env::var(MARKER_ENV).ok().as_deref()),
            signal: &SIGNAL,
            before_launch: watch_signals,
            poll: Duration::from_millis(100),
        })
    }

    /// `result`, unless it is the Keychain refusing this session: then
    /// `command` (`login`, `logout`, `status`) runs in the desktop session
    /// instead, with `out` and `err` getting its output as it comes.
    pub fn step<T>(
        &self,
        command: &str,
        result: Result<T>,
        out: &mut dyn Write,
        err: &mut dyn Write,
    ) -> Step<T> {
        match result {
            Err(e) if !self.inside && secrets::is_session_denied(&e) => {}
            other => return Step::Done(other),
        }
        if !self.launchctl.has_gui_session(self.uid) {
            return Step::Unavailable(format!(
                "nobody is logged in at this Mac's desktop, and this session can't use the \
                 login Keychain (an SSH session, for example). Log in at the Mac (or with \
                 Screen Sharing), then run `vrelay {command}` again."
            ));
        }
        let _ = writeln!(
            err,
            "This session can't use the login Keychain, so vrelay is running `{command}` in \
             your desktop session."
        );
        match self.run_job(out, err) {
            Ok(code) => Step::Relaunched(code),
            Err(e) => Step::Unavailable(format!(
                "could not run `{command}` in your desktop session: {e}"
            )),
        }
    }

    /// Makes the run's private folder, new and mode 0700: a folder that
    /// exists already is never used.
    fn make_folder(&self) -> Result<PathBuf> {
        use std::os::unix::fs::DirBuilderExt;
        ensure_dir(&self.state_dir)?;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        for attempt in 0..100u32 {
            let path = self
                .state_dir
                .join(format!("oneoff-{}-{nanos}-{attempt}", self.pid));
            match std::fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("create {}: {e}", path.display())),
            }
        }
        Err(format!(
            "could not make a new folder in {}",
            self.state_dir.display()
        ))
    }

    fn run_job(&self, out: &mut dyn Write, err: &mut dyn Write) -> Result<i32> {
        let label = format!("{LABEL_PREFIX}.{}", self.pid);
        let domain = format!("gui/{}", self.uid);
        let target = format!("{domain}/{label}");
        let folder = self.make_folder()?;
        // Removes the folder (and boots the job out, once it is loaded) on
        // every way out of here.
        let mut job = Running {
            launchctl: self.launchctl,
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
        })?;
        create_new_private(&plist, body.as_bytes())?;
        (self.before_launch)();
        job.loaded = true;
        if let Err(e) = self.launchctl.bootstrap(&domain, &plist) {
            job.loaded = false;
            return Err(e);
        }
        let mut tails = [Tail::new(&out_log), Tail::new(&err_log)];
        let mut checks = 0u32;
        let every =
            (Duration::from_secs(1).as_millis() / self.poll.as_millis().max(1)).max(1) as u32;
        loop {
            tails[0].drain(out)?;
            tails[1].drain(err)?;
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
            if checks.is_multiple_of(every) && !self.launchctl.is_loaded(&target) {
                tails[0].drain(out)?;
                tails[1].drain(err)?;
                return match read_exit(&exit_file) {
                    Some(code) => Ok(code),
                    None => Err("the job ended without saying how".into()),
                };
            }
            std::thread::sleep(self.poll);
        }
    }
}

/// The job as far as it has got; dropping it boots the job out (if it was
/// loaded) and removes its folder.
struct Running<'a> {
    launchctl: &'a dyn Launchctl,
    target: &'a str,
    folder: &'a Path,
    loaded: bool,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if self.loaded {
            if let Err(e) = self.launchctl.bootout(self.target) {
                eprintln!("vrelay: could not stop the job {}: {e}", self.target);
            }
        }
        if let Err(e) = std::fs::remove_dir_all(self.folder) {
            if e.kind() != std::io::ErrorKind::NotFound {
                eprintln!("vrelay: could not remove {}: {e}", self.folder.display());
            }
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

    fn drain(&mut self, to: &mut dyn Write) -> Result<()> {
        let Ok(mut f) = std::fs::File::open(&self.path) else {
            return Ok(());
        };
        if f.seek(SeekFrom::Start(self.offset)).is_err() {
            return Ok(());
        }
        let mut buf = Vec::new();
        if f.read_to_end(&mut buf).is_err() || buf.is_empty() {
            return Ok(());
        }
        self.offset += buf.len() as u64;
        // A closed pipe (the person's terminal went away) is not worth stopping for.
        let _ = to.write_all(&buf).and_then(|()| to.flush());
        Ok(())
    }
}

#[cfg(test)]
#[path = "desktop_tests.rs"]
mod tests;
