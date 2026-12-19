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

//! `desktop.rs` with a fake `launchctl`: nothing here ever reaches the real
//! one, the real launchd, or a real Keychain. The wrapper script is run for
//! real, under `/bin/sh`, with a fake `launchctl` script.

use super::*;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};

use crate::state::test_dir;

const UID: u32 = 501;

/// A `Write` the test can look into while the code under test writes.
#[derive(Clone, Default)]
pub(crate) struct Sink(pub Arc<Mutex<Vec<u8>>>);

impl Sink {
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

impl Write for Sink {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A terminal that went away.
struct Broken;

impl Write for Broken {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What a fake job does once it is bootstrapped, given its parsed plist.
type Job = Box<dyn Fn(&Parsed) + Send + Sync>;

pub(crate) struct Fake {
    pub gui: bool,
    pub bootstrap_error: Option<String>,
    /// What `launchctl print` says about the job now.
    pub state: Arc<Mutex<JobState>>,
    /// After a bootout, how long until launchd has let go of the job.
    pub unload_after: Duration,
    booted_out_at: Mutex<Option<Instant>>,
    folder: Mutex<Option<PathBuf>>,
    /// Whether the run's folder was still there when launchd let go.
    folder_when_gone: Mutex<Option<bool>>,
    pub calls: Mutex<Vec<String>>,
    pub plists: Mutex<Vec<Parsed>>,
    modes: Mutex<Vec<(u32, u32)>>,
    job: Job,
}

impl Fake {
    pub(crate) fn new(job: impl Fn(&Parsed) + Send + Sync + 'static) -> Fake {
        Fake {
            gui: true,
            bootstrap_error: None,
            state: Arc::new(Mutex::new(JobState::Missing)),
            unload_after: Duration::ZERO,
            booted_out_at: Mutex::default(),
            folder: Mutex::default(),
            folder_when_gone: Mutex::default(),
            calls: Mutex::default(),
            plists: Mutex::default(),
            modes: Mutex::default(),
            job: Box::new(job),
        }
    }
    pub(crate) fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    fn bootouts(&self) -> usize {
        self.calls()
            .iter()
            .filter(|c| c.starts_with("bootout"))
            .count()
    }
}

impl Launchctl for Fake {
    fn has_gui_session(&self, uid: u32) -> bool {
        self.calls.lock().unwrap().push(format!("print gui/{uid}"));
        self.gui
    }
    fn bootstrap(&self, domain: &str, plist: &Path) -> Result<()> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("bootstrap {domain}"));
        if let Some(e) = &self.bootstrap_error {
            return Err(e.clone());
        }
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        self.modes
            .lock()
            .unwrap()
            .push((mode(plist.parent().unwrap()), mode(plist)));
        *self.folder.lock().unwrap() = Some(plist.parent().unwrap().to_path_buf());
        let parsed = parse_plist(&std::fs::read_to_string(plist).unwrap());
        *self.state.lock().unwrap() = JobState::Running;
        (self.job)(&parsed);
        self.plists.lock().unwrap().push(parsed);
        Ok(())
    }
    fn bootout(&self, target: &str) -> Result<()> {
        self.calls.lock().unwrap().push(format!("bootout {target}"));
        *self.booted_out_at.lock().unwrap() = Some(Instant::now());
        Ok(())
    }
    fn job_state(&self, _: &str) -> JobState {
        if let Some(t) = *self.booted_out_at.lock().unwrap() {
            if t.elapsed() >= self.unload_after {
                let mut seen = self.folder_when_gone.lock().unwrap();
                if seen.is_none() {
                    *seen = Some(
                        self.folder
                            .lock()
                            .unwrap()
                            .as_ref()
                            .is_some_and(|f| f.exists()),
                    );
                }
                *self.state.lock().unwrap() = JobState::Missing;
            }
        }
        *self.state.lock().unwrap()
    }
}

/// What the test needs of a plist this module wrote.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Parsed {
    pub label: String,
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    pub out_path: PathBuf,
    pub err_path: PathBuf,
    pub run_at_load: bool,
    pub cwd: Option<String>,
}

impl Parsed {
    /// The command after the wrapper: vrelay and its arguments.
    pub(crate) fn command(&self) -> &[String] {
        &self.argv[HEAD..]
    }
    fn exit_file(&self) -> PathBuf {
        PathBuf::from(&self.argv[4])
    }
    fn folder(&self) -> PathBuf {
        PathBuf::from(&self.argv[8])
    }
}

/// `/bin/sh`, `-c`, the script, its name, exit file, pid, launchctl, target, folder.
const HEAD: usize = 9;

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#13;", "\r")
        .replace("&amp;", "&")
}

/// Reads the plist this module writes (it is not a general plist reader).
pub(crate) fn parse_plist(xml: &str) -> Parsed {
    let strings = |block: &str| -> Vec<String> {
        block
            .split("<string>")
            .skip(1)
            .map(|s| unescape(s.split("</string>").next().unwrap()))
            .collect()
    };
    let between = |from: &str, to: &str| -> String {
        let a = xml
            .find(from)
            .unwrap_or_else(|| panic!("no {from} in {xml}"))
            + from.len();
        let b = a + xml[a..].find(to).unwrap();
        xml[a..b].to_string()
    };
    let one = |key: &str| strings(&between(&format!("<key>{key}</key>"), "</string>\n")).remove(0);
    let argv = strings(&between("<key>ProgramArguments</key>", "</array>"));
    let env_block = between("<key>EnvironmentVariables</key>", "</dict>");
    let env = env_block
        .split("<key>")
        .skip(1)
        .map(|kv| {
            let (k, rest) = kv.split_once("</key>").unwrap();
            (unescape(k), strings(rest).remove(0))
        })
        .collect();
    Parsed {
        label: one("Label"),
        argv,
        env,
        out_path: PathBuf::from(one("StandardOutPath")),
        err_path: PathBuf::from(one("StandardErrorPath")),
        run_at_load: xml.contains("<key>RunAtLoad</key>\n  <true/>"),
        cwd: xml
            .contains("<key>WorkingDirectory</key>")
            .then(|| one("WorkingDirectory")),
    }
}

pub(crate) fn write_job_result(p: &Parsed, out: &str, err: &str, code: i32) {
    std::fs::write(&p.out_path, out).unwrap();
    std::fs::write(&p.err_path, err).unwrap();
    std::fs::write(p.exit_file(), format!("{code}\n")).unwrap();
}

pub(crate) struct Setup {
    pub state: PathBuf,
    pub signal: AtomicI32,
}

impl Setup {
    pub(crate) fn new(name: &str) -> Setup {
        Setup {
            state: test_dir(name),
            signal: AtomicI32::new(0),
        }
    }

    pub(crate) fn desktop<'a>(&'a self, fake: &'a Fake, args: &[&str]) -> Desktop<'a> {
        Desktop {
            launchctl: fake,
            uid: UID,
            pid: std::process::id(),
            exe: PathBuf::from("/opt/vrelay/bin/vrelay"),
            args: args.iter().map(|a| a.to_string()).collect(),
            env: vec![
                ("HOME".into(), "/Users/scratch".into()),
                ("VRELAY_HOME".into(), "/scratch/state".into()),
                (MARKER_ENV.into(), "1".into()),
            ],
            state_dir: self.state.clone(),
            cwd: None,
            inside: false,
            signal: &self.signal,
            before_launch: || {},
            poll: Duration::from_millis(10),
            check: Duration::from_millis(20),
            limits: Limits {
                login: Duration::from_secs(20),
                other: Duration::from_secs(20),
                grace: Duration::from_millis(100),
                unload: Duration::from_secs(2),
            },
            pid_alive: |_| true,
        }
    }

    /// Nothing the run made is left in the state folder.
    pub(crate) fn assert_clean(&self) {
        let left: Vec<_> = std::fs::read_dir(&self.state)
            .map(|d| {
                d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        let left: Vec<String> = left
            .into_iter()
            .filter(|n: &String| n.starts_with("oneoff-"))
            .collect();
        assert!(left.is_empty(), "left behind: {left:?}");
    }
}

fn run(d: &Desktop, command: &str) -> (Relaunch, Sink, Sink) {
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let r = d.relaunch(command, &mut out, &mut err);
    (r, out, err)
}

// What launchd says about a job (the samples are from a real Mac, macOS 27.2).

#[test]
fn launchds_account_of_a_job_is_read_as_measured() {
    let running = "gui/501/x = {\n\tactive count = 1\n\tpath = /tmp/x.plist\n\ttype = LaunchAgent\n\tstate = running\n\n\tprogram = /bin/sh\n\tpid = 4242\n\tlast exit code = (never exited)\n}\n";
    assert_eq!(parse_job_state(running), JobState::Running);
    let exited = running
        .replace("state = running", "state = not running")
        .replace("\tpid = 4242\n", "")
        .replace("(never exited)", "7");
    assert_eq!(parse_job_state(&exited), JobState::Exited(Some(7)));
    assert_eq!(
        parse_job_state(&exited.replace("= 7", "= 0")),
        JobState::Exited(Some(0))
    );
    // Not started yet: not over.
    let waiting = running.replace("state = running", "state = not running");
    assert_eq!(parse_job_state(&waiting), JobState::Running);
    // Ended by a signal: 128 plus it.
    let killed = waiting.replace(
        "last exit code = (never exited)",
        "last exit code = (never exited)\n\tlast terminating signal = Terminated: 15",
    );
    assert_eq!(parse_job_state(&killed), JobState::Exited(Some(143)));
    // Ended, but not understood: a failure, never a success.
    let odd = waiting.replace("(never exited)", "somehow");
    assert_eq!(parse_job_state(&odd), JobState::Exited(None));
    assert_eq!(
        parse_job_state(&waiting.replace("last exit code = (never exited)\n", "")),
        JobState::Exited(None)
    );
    // Nothing recognisable at all.
    assert_eq!(parse_job_state(""), JobState::Unknown);
    assert_eq!(parse_job_state("Could not find service"), JobState::Unknown);
}

#[test]
fn the_expiry_login_prints_is_read() {
    assert_eq!(
        parse_expiry("\n  Open:  https://x\n  Code:  AB\n  (expires in 5 minutes)\n"),
        Some(Duration::from_secs(300))
    );
    assert_eq!(
        parse_expiry("(expires in 10 minutes)"),
        Some(Duration::from_secs(600))
    );
    assert_eq!(
        parse_expiry("(expires in 40 seconds)"),
        Some(Duration::from_secs(40))
    );
    assert_eq!(
        parse_expiry("(expires in 1 second)"),
        Some(Duration::from_secs(1))
    );
    assert_eq!(parse_expiry("(expires in 5 parsecs)"), None);
    assert_eq!(parse_expiry("(expires in soon)"), None);
    assert_eq!(parse_expiry("expires in 5 minutes"), None);
    assert_eq!(parse_expiry("nothing"), None);
}

#[test]
fn a_refused_login_runs_again_in_the_desktop_session_with_the_same_arguments() {
    let s = Setup::new("desk-login");
    let fake =
        Fake::new(|p| write_job_result(p, "signed in as Studio\n", "  Code: ABCD-1234\n", 0));
    let args = ["login", "--name", "Studio \"Mac\" <1> & co"];
    let d = s.desktop(&fake, &args);
    let (r, out, err) = run(&d, "login");
    assert_eq!(r, Relaunch::Exit(0));

    let calls = fake.calls();
    assert_eq!(calls[0], "print gui/501");
    assert_eq!(calls[1], "bootstrap gui/501");
    let plists = fake.plists.lock().unwrap();
    let p = &plists[0];
    // Exactly vrelay and the arguments given, spaces and quotes intact.
    assert_eq!(
        p.command(),
        [
            "/opt/vrelay/bin/vrelay",
            "login",
            "--name",
            "Studio \"Mac\" <1> & co"
        ]
    );
    assert!(
        p.label.starts_with(&format!(
            "dev.vitruvian.vrelay.oneoff.{}-",
            std::process::id()
        )),
        "{}",
        p.label
    );
    assert_eq!(calls[2], format!("bootout gui/501/{}", p.label));
    assert!(p.env.contains(&(MARKER_ENV.to_string(), "1".to_string())));
    assert!(p
        .env
        .contains(&("VRELAY_HOME".to_string(), "/scratch/state".to_string())));
    assert!(p.run_at_load);
    // Its output comes back on the streams it was written to; one line first.
    assert_eq!(out.text(), "signed in as Studio\n");
    assert_eq!(
        err.text(),
        "This session can't use the login Keychain, so vrelay is running `login` in your \
         desktop session.\n  Code: ABCD-1234\n"
    );
    s.assert_clean();
}

#[test]
fn logout_and_status_run_in_the_desktop_session_under_their_own_names() {
    for command in ["logout", "status"] {
        let s = Setup::new(&format!("desk-{command}"));
        let fake = Fake::new(|p| write_job_result(p, "ok\n", "", 0));
        let d = s.desktop(&fake, &[command]);
        let (r, _, err) = run(&d, command);
        assert_eq!(r, Relaunch::Exit(0), "{command}");
        assert_eq!(
            fake.plists.lock().unwrap()[0].command()[1..],
            [command.to_string()]
        );
        assert!(err
            .text()
            .contains(&format!("running `{command}` in your desktop")));
        s.assert_clean();
    }
}

#[test]
fn the_jobs_exit_code_is_the_commands_and_everything_is_removed_when_it_fails() {
    let s = Setup::new("desk-fail");
    let fake = Fake::new(|p| write_job_result(p, "", "vrelay: the code expired\n", 1));
    let d = s.desktop(&fake, &["login"]);
    let (r, _, err) = run(&d, "login");
    assert_eq!(r, Relaunch::Exit(1));
    assert!(err.text().ends_with("vrelay: the code expired\n"));
    assert_eq!(fake.bootouts(), 1);
    s.assert_clean();
}

#[test]
fn the_output_is_shown_while_the_job_runs_not_after() {
    // login prints a URL and a code, then waits minutes for approval: the
    // person must see them at once.
    let s = Setup::new("desk-stream");
    let seen = Sink::default();
    let seen_by_job = seen.clone();
    let fake = Fake::new(move |p| {
        std::fs::write(
            &p.err_path,
            "  Open: https://example/device\n  Code: WXYZ\n",
        )
        .unwrap();
        let p = p.clone();
        let seen = seen_by_job.clone();
        std::thread::spawn(move || {
            // The job only goes on once the command has shown the code.
            let end = Instant::now() + Duration::from_secs(20);
            while !seen.text().contains("Code: WXYZ") && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
            let late = if seen.text().contains("Code: WXYZ") {
                "saw it\n"
            } else {
                "never saw it\n"
            };
            write_job_result(&p, late, "  Code: WXYZ\n", 0);
        });
    });
    let d = s.desktop(&fake, &["login"]);
    let mut out = Sink::default();
    let mut err = seen.clone();
    let r = d.relaunch("login", &mut out, &mut err);
    assert_eq!(r, Relaunch::Exit(0));
    assert_eq!(
        out.text(),
        "saw it\n",
        "the code was held back until the job ended"
    );
    s.assert_clean();
}

// The job's end, from launchd's own account of it, not only its exit file.

#[test]
fn a_job_that_ends_without_an_exit_file_is_read_from_launchd() {
    let s = Setup::new("desk-state-exit");
    // sh never got to write the file (it was killed, say); launchd says how it ended.
    let state = Arc::new(Mutex::new(JobState::Missing));
    let st = state.clone();
    let mut fake = Fake::new(move |p| {
        std::fs::write(&p.out_path, "partial\n").unwrap();
        *st.lock().unwrap() = JobState::Exited(Some(3));
    });
    fake.state = state;
    let d = s.desktop(&fake, &["status"]);
    let (r, out, _) = run(&d, "status");
    assert_eq!(r, Relaunch::Exit(3));
    assert_eq!(out.text(), "partial\n");
    assert_eq!(fake.bootouts(), 1);
    s.assert_clean();
}

#[test]
fn a_job_that_ends_in_a_way_launchd_does_not_explain_is_a_failure() {
    for ended in [JobState::Exited(None), JobState::Missing] {
        let s = Setup::new("desk-state-odd");
        let state = Arc::new(Mutex::new(JobState::Missing));
        let st = state.clone();
        let mut fake = Fake::new(move |_| *st.lock().unwrap() = ended);
        fake.state = state;
        let d = s.desktop(&fake, &["logout"]);
        let (r, _, _) = run(&d, "logout");
        let Relaunch::Unavailable(why) = r else {
            panic!("{r:?}")
        };
        assert!(
            why.contains("could not run `logout` in your desktop session"),
            "{why}"
        );
        assert!(why.contains("did not say how"), "{why}");
        s.assert_clean();
    }
}

#[test]
fn a_job_that_never_finishes_is_stopped_at_the_deadline() {
    let s = Setup::new("desk-deadline");
    let fake = Fake::new(|p| std::fs::write(&p.err_path, "still going\n").unwrap());
    let mut d = s.desktop(&fake, &["status"]);
    d.limits.other = Duration::from_millis(300);
    let started = Instant::now();
    let (r, _, err) = run(&d, "status");
    let Relaunch::Unavailable(why) = r else {
        panic!("{r:?}")
    };
    assert!(why.contains("did not finish within"), "{why}");
    assert!(why.contains("`status`"), "{why}");
    assert!(started.elapsed() < Duration::from_secs(15));
    assert!(err.text().contains("still going"));
    assert_eq!(fake.bootouts(), 1, "the job was not booted out");
    s.assert_clean();
}

#[test]
fn logins_deadline_is_the_expiry_it_prints() {
    let s = Setup::new("desk-login-expiry");
    let fake = Fake::new(|p| {
        std::fs::write(&p.err_path, "  Code:  AB\n  (expires in 0 minutes)\n").unwrap();
    });
    let mut d = s.desktop(&fake, &["login"]);
    // Without what it printed, this would wait a minute.
    d.limits.login = Duration::from_secs(60);
    let started = Instant::now();
    let (r, _, _) = run(&d, "login");
    assert!(
        matches!(r, Relaunch::Unavailable(ref w) if w.contains("did not finish")),
        "{r:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(fake.bootouts(), 1);
    s.assert_clean();

    // And with nothing printed, login's own limit applies.
    let s = Setup::new("desk-login-default");
    let fake = Fake::new(|_| {});
    let mut d = s.desktop(&fake, &["login"]);
    d.limits.login = Duration::from_millis(200);
    d.limits.other = Duration::from_secs(60);
    let started = Instant::now();
    let (r, _, _) = run(&d, "login");
    assert!(matches!(r, Relaunch::Unavailable(_)), "{r:?}");
    assert!(started.elapsed() < Duration::from_secs(20));
    s.assert_clean();
}

/// The code lasts from when it was made, not from when the job started: the
/// run waits the time left from when the code is shown (plus the margin).
#[test]
fn logins_deadline_counts_from_when_the_code_is_shown() {
    let s = Setup::new("desk-login-from-shown");
    let shown_at = Arc::new(Mutex::new(None));
    let at = shown_at.clone();
    let fake = Fake::new(move |p| {
        let p = p.clone();
        let at = at.clone();
        std::thread::spawn(move || {
            // Discovery and the code request take a while before it is shown.
            std::thread::sleep(Duration::from_millis(600));
            std::fs::write(&p.err_path, "  Code:  AB\n  (expires in 1 second)\n").unwrap();
            *at.lock().unwrap() = Some(Instant::now());
        });
    });
    let mut d = s.desktop(&fake, &["login"]);
    d.limits.login = Duration::from_secs(30);
    d.limits.grace = Duration::from_millis(100);
    let (r, _, _) = run(&d, "login");
    let ended = Instant::now();
    assert!(
        matches!(r, Relaunch::Unavailable(ref w) if w.contains("did not finish")),
        "{r:?}"
    );
    let left = ended.duration_since(shown_at.lock().unwrap().unwrap());
    // The code's whole second (and the margin) after it was shown: counted
    // from the start of the job it would have been stopped 0.6 s too early.
    assert!(
        left >= Duration::from_millis(1100),
        "stopped {left:?} after the code was shown"
    );
    assert_eq!(fake.bootouts(), 1);
    s.assert_clean();
}

#[test]
fn a_long_stderr_of_multi_byte_text_does_not_panic_the_watch_for_the_expiry() {
    // Over 4 KiB of 3-byte characters, with no expiry text: the cut that keeps
    // the tail falls inside a character unless it is moved to a boundary.
    let s = Setup::new("desk-multibyte");
    let noise = "日".repeat(2000);
    let n = noise.clone();
    let fake = Fake::new(move |p| write_job_result(p, "", &n, 0));
    let d = s.desktop(&fake, &["login"]);
    let (r, _, err) = run(&d, "login");
    assert_eq!(r, Relaunch::Exit(0));
    assert!(err.text().contains(&noise));
    s.assert_clean();

    let mut text = "日".repeat(2000);
    assert_ne!(
        (text.len() - 1024) % 3,
        0,
        "the cut would be on a boundary anyway"
    );
    keep_tail(&mut text, 1024);
    assert!(text.len() <= 1024 && text.len() >= 1022 && text.chars().all(|c| c == '日'));
    let mut short = String::from("ab");
    keep_tail(&mut short, 1024);
    assert_eq!(short, "ab");
}

#[test]
fn the_folder_is_removed_only_after_launchd_has_let_go_of_the_job() {
    let s = Setup::new("desk-unload");
    let mut fake = Fake::new(|p| write_job_result(p, "", "", 0));
    fake.unload_after = Duration::from_millis(300);
    let d = s.desktop(&fake, &["status"]);
    let (r, _, _) = run(&d, "status");
    assert_eq!(r, Relaunch::Exit(0));
    assert_eq!(
        *fake.folder_when_gone.lock().unwrap(),
        Some(true),
        "the folder was removed while the job could still write to it"
    );
    s.assert_clean();
}

#[test]
fn a_folder_that_will_not_go_the_first_time_is_tried_once_more() {
    let tries = std::sync::atomic::AtomicU32::new(0);
    let r = remove_folder(Path::new("/x"), |_| {
        if tries.fetch_add(1, Ordering::SeqCst) == 0 {
            Err(std::io::Error::other("directory not empty"))
        } else {
            Ok(())
        }
    });
    assert!(r.is_ok());
    assert_eq!(tries.load(Ordering::SeqCst), 2);
    // Twice is the limit, and a folder that is already gone is fine.
    let tries = std::sync::atomic::AtomicU32::new(0);
    let r = remove_folder(Path::new("/x"), |_| {
        tries.fetch_add(1, Ordering::SeqCst);
        Err(std::io::Error::other("busy"))
    });
    assert!(r.is_err());
    assert_eq!(tries.load(Ordering::SeqCst), 2);
    assert!(remove_folder(
        Path::new("/x"),
        |_| Err(std::io::ErrorKind::NotFound.into())
    )
    .is_ok());
}

#[test]
fn a_terminal_that_went_away_stops_the_job() {
    let s = Setup::new("desk-broken-pipe");
    let fake = Fake::new(|p| std::fs::write(&p.out_path, "output nobody can read\n").unwrap());
    let d = s.desktop(&fake, &["status"]);
    let mut err = Sink::default();
    let r = d.relaunch("status", &mut Broken, &mut err);
    let Relaunch::Unavailable(why) = r else {
        panic!("{r:?}")
    };
    assert!(why.contains("could not be shown"), "{why}");
    assert_eq!(fake.bootouts(), 1);
    s.assert_clean();
}

#[test]
fn the_job_never_relaunches_itself() {
    let s = Setup::new("desk-inside");
    let fake = Fake::new(|_| panic!("started a job"));
    let mut d = s.desktop(&fake, &["login"]);
    d.inside = true;
    let (r, _, err) = run(&d, "login");
    assert_eq!(r, Relaunch::Inside);
    assert!(fake.calls().is_empty(), "{:?}", fake.calls());
    assert!(err.text().is_empty());
    assert!(is_inside(Some("1")));
    assert!(!is_inside(None) && !is_inside(Some("")) && !is_inside(Some("0")));
}

#[test]
fn nobody_at_the_desktop_is_a_clear_error_and_nothing_is_started() {
    for command in ["login", "logout"] {
        let s = Setup::new(&format!("desk-nogui-{command}"));
        let mut fake = Fake::new(|_| panic!("started a job"));
        fake.gui = false;
        let d = s.desktop(&fake, &[command]);
        let (r, _, err) = run(&d, command);
        let Relaunch::Unavailable(why) = r else {
            panic!("{r:?}")
        };
        assert!(
            why.contains("nobody is logged in at this Mac's desktop"),
            "{why}"
        );
        assert!(why.contains("Screen Sharing"), "{why}");
        assert!(why.contains(&format!("`vrelay {command}` again")), "{why}");
        assert_eq!(fake.calls(), ["print gui/501"]);
        assert!(
            err.text().is_empty(),
            "said it was running something: {}",
            err.text()
        );
        s.assert_clean();
    }
}

#[test]
fn a_job_launchd_will_not_start_is_an_error_and_leaves_nothing() {
    let s = Setup::new("desk-bootstrap-fails");
    let mut fake = Fake::new(|_| panic!("started a job"));
    fake.bootstrap_error =
        Some("launchctl bootstrap failed (exit status: 5): Input/output error".into());
    let d = s.desktop(&fake, &["status"]);
    let (r, _, _) = run(&d, "status");
    let Relaunch::Unavailable(why) = r else {
        panic!("{r:?}")
    };
    assert!(
        why.contains("could not run `status` in your desktop session"),
        "{why}"
    );
    assert!(why.contains("Input/output error"), "{why}");
    // Never loaded, so nothing to boot out.
    assert_eq!(fake.bootouts(), 0);
    s.assert_clean();
}

#[test]
fn ctrl_c_stops_the_job_and_removes_everything_and_exits_as_a_signal_does() {
    let s = Setup::new("desk-sigint");
    // A job that runs until it is booted out.
    let fake = Fake::new(|p| std::fs::write(&p.err_path, "  Code: SLOW\n").unwrap());
    let d = s.desktop(&fake, &["login"]);
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let r = std::thread::scope(|sc| {
        sc.spawn(|| {
            std::thread::sleep(Duration::from_millis(100));
            s.signal.store(libc::SIGINT, Ordering::SeqCst);
        });
        d.relaunch("login", &mut out, &mut err)
    });
    assert_eq!(r, Relaunch::Exit(130));
    assert!(err.text().contains("Code: SLOW"));
    assert_eq!(fake.bootouts(), 1, "{:?}", fake.calls());
    s.assert_clean();

    // SIGTERM (and SIGHUP, an SSH connection dropping) the same.
    for (sig, code) in [(libc::SIGTERM, 143), (libc::SIGHUP, 129)] {
        let s = Setup::new(&format!("desk-sig{sig}"));
        s.signal.store(sig, Ordering::SeqCst);
        let fake = Fake::new(|_| {});
        let d = s.desktop(&fake, &["login"]);
        let (r, _, _) = run(&d, "login");
        assert_eq!(r, Relaunch::Exit(code), "{sig}");
        assert_eq!(fake.bootouts(), 1);
        s.assert_clean();
    }
}

#[test]
fn the_runs_files_are_private_and_new_every_time() {
    let s = Setup::new("desk-private");
    let fake = Fake::new(|p| write_job_result(p, "", "", 0));
    let d = s.desktop(&fake, &["status"]);
    run(&d, "status");
    run(&d, "status");
    let modes = fake.modes.lock().unwrap().clone();
    assert_eq!(
        modes,
        [(0o700, 0o600), (0o700, 0o600)],
        "folder and plist modes"
    );
    let plists = fake.plists.lock().unwrap().clone();
    let p = &plists[0];
    assert!(p.folder().starts_with(&s.state));
    assert!(p
        .folder()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("oneoff-"));
    // The label is not the pid alone: two runs by one process differ.
    assert_ne!(plists[0].label, plists[1].label);
    assert_ne!(plists[0].folder(), plists[1].folder());

    // A folder somebody made at the name it would take is never reused.
    let (first, _) = d.make_folder().unwrap();
    let (second, _) = d.make_folder().unwrap();
    assert_ne!(first, second);
    assert_eq!(
        std::fs::metadata(&first).unwrap().permissions().mode() & 0o777,
        0o700
    );
    create_new_private(&first.join("x"), b"1").unwrap();
    assert!(
        create_new_private(&first.join("x"), b"2").is_err(),
        "O_EXCL"
    );
    let _ = std::fs::remove_dir_all(&s.state);
}

#[test]
fn what_a_dead_run_left_behind_is_cleaned_up_by_the_next() {
    let s = Setup::new("desk-sweep");
    std::fs::create_dir_all(&s.state).unwrap();
    let dead = s.state.join("oneoff-111-5-0");
    let alive = s.state.join("oneoff-222-5-0");
    let other = s.state.join("not-ours");
    for d in [&dead, &alive, &other] {
        std::fs::create_dir_all(d).unwrap();
    }
    let fake = Fake::new(|p| write_job_result(p, "", "", 0));
    *fake.state.lock().unwrap() = JobState::Running;
    let mut d = s.desktop(&fake, &["status"]);
    d.pid_alive = |pid| pid == 222;
    let (r, _, _) = run(&d, "status");
    assert_eq!(r, Relaunch::Exit(0));
    assert!(!dead.exists(), "the dead run's folder is still there");
    assert!(alive.exists(), "a run whose command is alive was touched");
    assert!(other.exists(), "something that is not ours was touched");
    // Its job, which launchd still had, was booted out under its own label.
    assert!(
        fake.calls()
            .contains(&"bootout gui/501/dev.vitruvian.vrelay.oneoff.111-5-0".to_string()),
        "{:?}",
        fake.calls()
    );
    let _ = std::fs::remove_dir_all(&s.state);
}

/// The small window where the outer command is killed after the wrapper's last
/// look at it and before the exit file: the job has finished but launchd still
/// has it loaded. The next run boots it out.
#[test]
fn a_finished_job_launchd_still_has_is_booted_out_by_the_next_run() {
    let s = Setup::new("desk-sweep-finished");
    std::fs::create_dir_all(&s.state).unwrap();
    let dead = s.state.join("oneoff-333-9-0");
    std::fs::create_dir_all(&dead).unwrap();
    let fake = Fake::new(|p| write_job_result(p, "", "", 0));
    *fake.state.lock().unwrap() = JobState::Exited(Some(0));
    let mut d = s.desktop(&fake, &["status"]);
    d.pid_alive = |_| false;
    // The first thing the run does is look for what an earlier one left.
    d.sweep_dead_runs();
    assert_eq!(
        fake.calls(),
        ["bootout gui/501/dev.vitruvian.vrelay.oneoff.333-9-0"]
    );
    assert!(!dead.exists());
    let _ = std::fs::remove_dir_all(&s.state);
}

// The plist.

fn spec<'a>(
    dir: &'a Path,
    args: &'a [String],
    env: &'a [(String, String)],
    exe: &'a Path,
) -> JobSpec<'a> {
    JobSpec {
        label: "dev.vitruvian.vrelay.oneoff.42-1-0",
        target: "gui/501/dev.vitruvian.vrelay.oneoff.42-1-0",
        folder: dir,
        exit_file: Path::new("/x/exit"),
        out_log: Path::new("/x/out.log"),
        err_log: Path::new("/x/err.log"),
        outer_pid: 42,
        launchctl: "/bin/launchctl",
        exe,
        args,
        env,
        cwd: Some(Path::new("/Users/me/work")),
    }
}

fn awkward_args() -> Vec<String> {
    [
        "login",
        "--name",
        "Studio Mac",
        "it's \"quoted\"",
        "a<b>&c",
        "&amp; &lt;",
        "tab\there",
        "two\nlines",
        "carriage\rreturn",
        "ünï © 日本 🙂",
        "",
        " leading and trailing ",
        "$HOME `x` $(y) \\ ; |",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

fn sample_env() -> Vec<(String, String)> {
    vec![
        ("VRELAY_X".to_string(), "a&b <c>".to_string()),
        (MARKER_ENV.to_string(), "1".to_string()),
    ]
}

#[test]
fn the_plist_carries_exactly_the_arguments_given() {
    let dir = PathBuf::from("/s/oneoff-1");
    let args = awkward_args();
    let env = sample_env();
    let exe = PathBuf::from("/Applications/My Tools/vrelay");
    let xml = job_plist(&spec(&dir, &args, &env, &exe)).unwrap();
    let p = parse_plist(&xml);
    let mut want = vec![exe.display().to_string()];
    want.extend(args.iter().cloned());
    assert_eq!(p.command(), want.as_slice());
    assert_eq!(p.argv[0..3], ["/bin/sh", "-c", SCRIPT]);
    assert_eq!(p.env, env);
    assert_eq!(p.cwd.as_deref(), Some("/Users/me/work"));
}

#[test]
fn the_plist_is_one_launchd_reads() {
    // plutil is the system's own plist reader; where there is none (Linux
    // CI) the shape is held by the test above.
    let plutil = Path::new("/usr/bin/plutil");
    if !plutil.exists() {
        eprintln!("no plutil here; skipped");
        return;
    }
    let dir = PathBuf::from("/s/oneoff-1");
    let args = awkward_args();
    let env = sample_env();
    let exe = PathBuf::from("/Applications/My Tools/vrelay");
    let xml = job_plist(&spec(&dir, &args, &env, &exe)).unwrap();
    let scratch = test_dir("desk-plutil");
    std::fs::create_dir_all(&scratch).unwrap();
    let file = scratch.join("job.plist");
    std::fs::write(&file, &xml).unwrap();
    let lint = std::process::Command::new(plutil)
        .arg("-lint")
        .arg(&file)
        .output()
        .unwrap();
    assert!(
        lint.status.success(),
        "{}{}",
        String::from_utf8_lossy(&lint.stdout),
        String::from_utf8_lossy(&lint.stderr)
    );
    let json = std::process::Command::new(plutil)
        .args(["-convert", "json", "-o", "-"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(json.status.success());
    let v: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    let argv: Vec<String> = v["ProgramArguments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_string())
        .collect();
    let mut want = vec![exe.display().to_string()];
    want.extend(args.iter().cloned());
    assert_eq!(argv[HEAD..], want[..]);
    assert_eq!(v["EnvironmentVariables"][MARKER_ENV], "1");
    assert_eq!(v["EnvironmentVariables"]["VRELAY_X"], "a&b <c>");
    assert_eq!(v["Label"], "dev.vitruvian.vrelay.oneoff.42-1-0");
    assert_eq!(v["RunAtLoad"], true);
    assert_eq!(v["WorkingDirectory"], "/Users/me/work");
    let _ = std::fs::remove_dir_all(&scratch);
}

#[test]
fn an_argument_a_plist_cannot_hold_is_refused_before_anything_starts() {
    let s = Setup::new("desk-ctrl");
    let fake = Fake::new(|_| panic!("started a job"));
    let d = s.desktop(&fake, &["login", "--name", "bell\u{7}"]);
    let (r, _, _) = run(&d, "login");
    let Relaunch::Unavailable(why) = r else {
        panic!("{r:?}")
    };
    assert!(why.contains("a launchd job cannot carry"), "{why}");
    assert_eq!(fake.bootouts(), 0);
    assert!(!fake.calls().iter().any(|c| c.starts_with("bootstrap")));
    s.assert_clean();
}

// What the job is told about the process that starts it.

#[test]
fn the_jobs_environment_is_absolute_and_leaves_out_what_a_plist_cannot_hold() {
    let cwd = PathBuf::from("/Users/me/work");
    let os = |k: &str, v: &str| (OsString::from(k), OsString::from(v));
    let env = forwarded_env(
        [
            os("VRELAY_HOME", "state"),
            os("VRELAY_LOG_DIR", "../logs"),
            os("HOME", "relhome"),
            os("VRELAY_RELAY_URL", "https://relay.example"),
            os("VRELAY_SECRETS", "file"),
            os("PATH", "/usr/bin"),
            os("SSH_AUTH_SOCK", "/tmp/x"),
            os(MARKER_ENV, "0"),
            // Not UTF-8: cannot be in a plist, and must not panic.
            (
                OsString::from("VRELAY_BAD"),
                OsString::from_vec(vec![0xff, 0xfe]),
            ),
            (OsString::from_vec(vec![0xff]), OsString::from("x")),
        ],
        Some(&cwd),
    );
    let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    assert_eq!(get("VRELAY_HOME"), Some("/Users/me/work/state"));
    assert_eq!(get("VRELAY_LOG_DIR"), Some("/Users/me/work/../logs"));
    assert_eq!(get("HOME"), Some("/Users/me/work/relhome"));
    assert_eq!(get("VRELAY_RELAY_URL"), Some("https://relay.example"));
    assert_eq!(get("VRELAY_SECRETS"), Some("file"));
    assert_eq!(get("PATH"), None);
    assert_eq!(get("SSH_AUTH_SOCK"), None);
    assert_eq!(get("VRELAY_BAD"), None);
    // The marker is ours: once, last, whatever the environment said.
    assert_eq!(env.iter().filter(|(k, _)| k == MARKER_ENV).count(), 1);
    assert_eq!(
        env.last().unwrap(),
        &(MARKER_ENV.to_string(), "1".to_string())
    );
    // Already absolute: as it is.
    let env = forwarded_env([os("VRELAY_HOME", "/abs/state")], Some(&cwd));
    assert_eq!(
        env[0],
        ("VRELAY_HOME".to_string(), "/abs/state".to_string())
    );
}

#[test]
fn desktop_for_this_process_takes_what_it_needs_from_it() {
    let fake = Fake::new(|_| {});
    let os = |k: &str, v: &str| (OsString::from(k), OsString::from(v));
    let d = Desktop::from_process(
        &fake,
        501,
        4242,
        PathBuf::from("/opt/vrelay"),
        vec!["login".into(), "--name".into(), "A B".into()],
        [os("VRELAY_HOME", "rel/state"), os("HOME", "/Users/me")],
        None,
        Some(PathBuf::from("/Users/me/work")),
        Path::new("rel/state"),
    );
    assert!(!d.inside);
    assert_eq!((d.uid, d.pid), (501, 4242));
    assert_eq!(d.args, ["login", "--name", "A B"]);
    assert_eq!(
        d.state_dir,
        Path::new("/Users/me/work/rel/state"),
        "made absolute"
    );
    assert!(d
        .env
        .contains(&("VRELAY_HOME".into(), "/Users/me/work/rel/state".into())));
    assert_eq!(d.cwd.as_deref(), Some(Path::new("/Users/me/work")));
    // The marker in the environment says this is the job.
    let inside = Desktop::from_process(
        &fake,
        501,
        1,
        PathBuf::from("/x"),
        vec![],
        [],
        Some("1"),
        None,
        Path::new("/s"),
    );
    assert!(inside.inside);
    assert_eq!(inside.state_dir, Path::new("/s"));
}

// The wrapper script, run for real under /bin/sh with a fake launchctl.

struct Wrapper {
    dir: PathBuf,
    fake_launchctl: PathBuf,
}

impl Wrapper {
    fn new(name: &str) -> Wrapper {
        let dir = test_dir(name);
        std::fs::create_dir_all(&dir).unwrap();
        let fake_launchctl = dir.join("launchctl");
        // Records its arguments, and what was true when it was called:
        // whether the job's folder was there, and whether vrelay was running.
        std::fs::write(
            &fake_launchctl,
            format!(
                "#!/bin/sh\n\
                 d={d}\n\
                 echo \"$@\" >> \"$d/launchctl.calls\"\n\
                 if [ -d \"$d/job\" ]; then echo folder-present >> \"$d/launchctl.calls\"; else echo folder-gone >> \"$d/launchctl.calls\"; fi\n\
                 if [ -f \"$d/child.pid\" ] && kill -0 \"$(cat \"$d/child.pid\")\" 2>/dev/null; then echo child-alive >> \"$d/launchctl.calls\"; else echo child-dead >> \"$d/launchctl.calls\"; fi\n",
                d = dir.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake_launchctl, std::fs::Permissions::from_mode(0o755)).unwrap();
        Wrapper {
            dir,
            fake_launchctl,
        }
    }

    fn command(&self, outer: u32, run: &[&str]) -> std::process::Command {
        let job = self.dir.join("job");
        std::fs::create_dir_all(&job).unwrap();
        let mut c = std::process::Command::new("/bin/sh");
        c.args(["-c", SCRIPT, "vrelay-desktop-job"])
            .arg(job.join("exit"))
            .arg(outer.to_string())
            .arg(&self.fake_launchctl)
            .arg("gui/501/dev.vitruvian.vrelay.oneoff.1")
            .arg(&job)
            .args(run)
            .stdin(std::process::Stdio::null());
        c
    }

    /// A command that records its pid and then runs `then`. The pid is
    /// written beside the file and moved into place, so `child.pid` exists
    /// only once it holds the whole pid: a test that sees it and signals the
    /// wrapper at once cannot catch the shell between creating the file and
    /// writing to it (it then read an empty pid).
    fn recording(&self, then: &str) -> [String; 3] {
        let d = self.dir.display();
        [
            "/bin/sh".into(),
            "-c".into(),
            format!("echo $$ > {d}/child.pid.tmp && mv {d}/child.pid.tmp {d}/child.pid; {then}"),
        ]
    }

    /// Waits until the command has recorded its pid (it is running).
    fn wait_for_the_command(&self) {
        let end = Instant::now() + Duration::from_secs(60);
        while !self.dir.join("child.pid").exists() {
            assert!(Instant::now() < end, "the command never started");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("launchctl.calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn child_pid(&self) -> i32 {
        std::fs::read_to_string(self.dir.join("child.pid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }
}

/// A process the test can kill: stands for the command that started the job.
fn stand_in_for_the_outer_command() -> std::process::Child {
    std::process::Command::new("/bin/sleep")
        .arg("60")
        .spawn()
        .unwrap()
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

#[test]
fn the_wrapper_passes_arguments_through_untouched_and_reports_the_exit_code() {
    let w = Wrapper::new("desk-wrap-ok");
    // The "vrelay" here prints each argument on a line and exits 7.
    let out = w
        .command(
            std::process::id(),
            &[
                "/bin/sh",
                "-c",
                "for a in \"$@\"; do printf '[%s]\\n' \"$a\"; done; echo oops >&2; exit 7",
                "x",
                "a b",
                "it's \"q\"",
                "$HOME `x`",
                "",
                "two\nlines",
            ],
        )
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(7));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "[a b]\n[it's \"q\"]\n[$HOME `x`]\n[]\n[two\nlines]\n"
    );
    assert_eq!(String::from_utf8_lossy(&out.stderr), "oops\n");
    // Written whole: the file, no half-written one beside it.
    assert_eq!(read_exit(&w.dir.join("job/exit")), Some(7));
    assert!(!w.dir.join("job/exit.tmp").exists());
    // The command that started it was there throughout: nothing booted out,
    // and the folder is left for it.
    assert!(w.calls().is_empty(), "{:?}", w.calls());
    assert!(w.dir.join("job").exists());
    let _ = std::fs::remove_dir_all(&w.dir);
}

/// Runs the wrapper and waits for it, but not forever: a wrapper still running
/// after 30 seconds fails the test by name, where a hang used to run into the
/// test target's timeout and say nothing of which test it was (#6976).
fn finishes(mut wrapper: std::process::Command) -> std::process::ExitStatus {
    let mut child = wrapper.spawn().unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the wrapper was still running after 30 seconds");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_wrapper_reports_success_and_a_command_that_cannot_be_started() {
    let w = Wrapper::new("desk-wrap-zero");
    let st = finishes(w.command(std::process::id(), &["/bin/sh", "-c", "exit 0"]));
    assert_eq!(st.code(), Some(0));
    assert_eq!(read_exit(&w.dir.join("job/exit")), Some(0));
    // Not found: the shell says 127, and that is what is reported, not a hang.
    let mut not_found = w.command(std::process::id(), &["/nonexistent/vrelay", "status"]);
    not_found.stderr(std::process::Stdio::null());
    let st = finishes(not_found);
    assert_eq!(st.code(), Some(127));
    assert_eq!(read_exit(&w.dir.join("job/exit")), Some(127));
    let _ = std::fs::remove_dir_all(&w.dir);
}

/// A command that ends at once ends the wrapper too, every time. It once ended
/// before the wrapper's ticker had dropped the TERM trap it starts with, the
/// wrapper's SIGTERM to it ran that trap instead of stopping it, and the
/// wrapper waited for the ticker forever (#6976: 9 runs in 6,000 under dash,
/// Linux's `/bin/sh`). 500 runs catch that race about half the time it is
/// back, and name this test when they do, where it used to be a rare timeout
/// of the whole target.
#[test]
fn the_wrapper_ends_every_time_when_the_command_ends_at_once() {
    let w = Wrapper::new("desk-wrap-instant");
    for _ in 0..500 {
        let st = finishes(w.command(std::process::id(), &["/bin/sh", "-c", "exit 0"]));
        assert_eq!(st.code(), Some(0));
    }
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn the_wrapper_stops_the_command_before_it_boots_the_job_out_when_the_outer_command_dies() {
    let w = Wrapper::new("desk-wrap-orphan");
    let mut outer = stand_in_for_the_outer_command();
    let [sh, c, script] = w.recording("exec /bin/sleep 60");
    let mut job = w
        .command(outer.id(), &[&sh, &c, &script])
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    // Wait for the command to be running, then kill the outer command (SIGKILL:
    // it gets no chance to clean up).
    w.wait_for_the_command();
    let started = Instant::now();
    outer.kill().unwrap();
    outer.wait().unwrap();
    let status = job.wait().unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "it kept waiting"
    );
    // Not a normal end: it became the `launchctl bootout` (the fake one, here).
    assert_eq!(status.code(), Some(0), "{status:?}");
    assert_eq!(
        w.calls(),
        [
            "bootout gui/501/dev.vitruvian.vrelay.oneoff.1",
            // When bootout was called: the folder already removed, the command
            // already stopped (the other way round, launchd's SIGTERM would
            // have ended the wrapper before it did either).
            "folder-gone",
            "child-dead"
        ]
    );
    assert!(!alive(w.child_pid()), "the command is still running");
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn the_wrapper_notices_an_outer_command_that_died_as_the_command_ended() {
    // The command ends within the second the watcher sleeps (a fast `status`
    // or `logout`): the end is noticed by looking again, not only by the watcher.
    let w = Wrapper::new("desk-wrap-late");
    let mut outer = stand_in_for_the_outer_command();
    let outer_pid = outer.id();
    let [sh, c, script] = w.recording(&format!("kill -9 {outer_pid}; /bin/sleep 0.3; exit 5"));
    let reaper = std::thread::spawn(move || outer.wait().unwrap());
    let status = w
        .command(outer_pid, &[&sh, &c, &script])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    reaper.join().unwrap();
    assert_eq!(status.code(), Some(0), "{status:?}");
    assert_eq!(
        w.calls(),
        [
            "bootout gui/501/dev.vitruvian.vrelay.oneoff.1",
            "folder-gone",
            "child-dead"
        ]
    );
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn the_wrapper_stops_the_command_when_launchd_boots_the_job_out() {
    // `bootout` from the outer command's own cleanup is a SIGTERM to the wrapper.
    let w = Wrapper::new("desk-wrap-term");
    let [sh, c, script] = w.recording("exec /bin/sleep 60");
    let mut job = w
        .command(std::process::id(), &[&sh, &c, &script])
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    w.wait_for_the_command();
    // SAFETY: a plain signal to a child of this test.
    unsafe { libc::kill(job.id() as i32, libc::SIGTERM) };
    let status = job.wait().unwrap();
    assert_eq!(status.code(), Some(143), "{status:?}");
    assert!(!alive(w.child_pid()), "the command is still running");
    // The outer command is alive, so the folder is its to remove, and the
    // wrapper does not boot itself out.
    assert!(w.dir.join("job").exists());
    assert!(w.calls().is_empty(), "{:?}", w.calls());
    let _ = std::fs::remove_dir_all(&w.dir);
}

/// vrelay runs from `Vitruvian Desktop Relay.app`, whose name has a space: the job
/// must run the executable inside it as one argument, never split in two.
#[test]
fn one_off_wrapper_quotes_path_with_space() {
    // The rendered plist names the whole path as one program argument.
    let exe = PathBuf::from("/tmp/x/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay");
    let dir = PathBuf::from("/s/oneoff-1");
    let args = vec!["status".to_string()];
    let xml = job_plist(&spec(&dir, &args, &[], &exe)).unwrap();
    assert!(
        xml.contains(
            "<string>/tmp/x/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay</string>\n    \
             <string>status</string>"
        ),
        "{xml}"
    );
    let p = parse_plist(&xml);
    assert_eq!(p.command(), [exe.display().to_string(), "status".into()]);

    // And run as launchd would run it: the plist's own ProgramArguments, with
    // a fake vrelay at such a path that prints its arguments.
    let w = Wrapper::new("desk-wrap-space");
    let app_exe = w
        .dir
        .join("x/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay");
    std::fs::create_dir_all(app_exe.parent().unwrap()).unwrap();
    std::fs::write(
        &app_exe,
        "#!/bin/sh\necho \"ran $0\"; for a in \"$@\"; do printf '[%s]\\n' \"$a\"; done; exit 3\n",
    )
    .unwrap();
    std::fs::set_permissions(&app_exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let job = w.dir.join("job");
    std::fs::create_dir_all(&job).unwrap();
    let exit_file = job.join("exit");
    let launchctl = w.fake_launchctl.display().to_string();
    let args = vec!["status".to_string(), "a b".to_string()];
    let spec = JobSpec {
        label: "dev.vitruvian.vrelay.oneoff.1",
        target: "gui/501/dev.vitruvian.vrelay.oneoff.1",
        folder: &job,
        exit_file: &exit_file,
        out_log: Path::new("/x/out.log"),
        err_log: Path::new("/x/err.log"),
        // This test process stands for the outer command, alive throughout.
        outer_pid: std::process::id(),
        launchctl: &launchctl,
        exe: &app_exe,
        args: &args,
        env: &[],
        cwd: None,
    };
    let argv = parse_plist(&job_plist(&spec).unwrap()).argv;
    let out = std::process::Command::new(&argv[0])
        .args(&argv[1..])
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("ran {}\n[status]\n[a b]\n", app_exe.display())
    );
    assert_eq!(std::fs::read_to_string(&exit_file).unwrap().trim(), "3");
    assert!(w.calls().is_empty(), "{:?}", w.calls());
    let _ = std::fs::remove_dir_all(&w.dir);
}
