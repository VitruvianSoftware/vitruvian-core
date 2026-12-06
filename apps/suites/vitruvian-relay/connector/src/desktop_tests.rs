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
use crate::secrets::DeniedInSession;
use crate::state::test_dir;
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};

const UID: u32 = 501;

/// A `Write` the test can look into while the code under test writes.
#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Sink {
    fn text(&self) -> String {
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

/// What a fake job does once it is bootstrapped, given its parsed plist.
type Job = Box<dyn Fn(&Parsed) + Send + Sync>;

struct Fake {
    gui: bool,
    bootstrap_error: Option<String>,
    /// Still loaded after it ran (as a real one is until booted out)?
    loaded: Arc<Mutex<bool>>,
    calls: Mutex<Vec<String>>,
    plists: Mutex<Vec<Parsed>>,
    modes: Mutex<Vec<(u32, u32)>>,
    job: Job,
}

impl Fake {
    fn new(job: impl Fn(&Parsed) + Send + Sync + 'static) -> Fake {
        Fake {
            gui: true,
            bootstrap_error: None,
            loaded: Arc::new(Mutex::new(false)),
            calls: Mutex::default(),
            plists: Mutex::default(),
            modes: Mutex::default(),
            job: Box::new(job),
        }
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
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
        let parsed = parse_plist(&std::fs::read_to_string(plist).unwrap());
        *self.loaded.lock().unwrap() = true;
        (self.job)(&parsed);
        self.plists.lock().unwrap().push(parsed);
        Ok(())
    }
    fn bootout(&self, target: &str) -> Result<()> {
        self.calls.lock().unwrap().push(format!("bootout {target}"));
        *self.loaded.lock().unwrap() = false;
        Ok(())
    }
    fn is_loaded(&self, _: &str) -> bool {
        *self.loaded.lock().unwrap()
    }
}

/// What the test needs of a plist this module wrote.
#[derive(Debug, Clone, PartialEq)]
struct Parsed {
    label: String,
    argv: Vec<String>,
    env: Vec<(String, String)>,
    out_path: PathBuf,
    err_path: PathBuf,
    run_at_load: bool,
}

impl Parsed {
    /// The command after the wrapper: vrelay and its arguments.
    fn command(&self) -> &[String] {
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
fn parse_plist(xml: &str) -> Parsed {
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
    }
}

fn write_job_result(p: &Parsed, out: &str, err: &str, code: i32) {
    std::fs::write(&p.out_path, out).unwrap();
    std::fs::write(&p.err_path, err).unwrap();
    std::fs::write(p.exit_file(), format!("{code}\n")).unwrap();
}

struct Setup {
    state: PathBuf,
    signal: AtomicI32,
}

impl Setup {
    fn new(name: &str) -> Setup {
        Setup {
            state: test_dir(name),
            signal: AtomicI32::new(0),
        }
    }

    fn desktop<'a>(&'a self, fake: &'a Fake, args: &[&str]) -> Desktop<'a> {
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
            inside: false,
            signal: &self.signal,
            before_launch: || {},
            poll: Duration::from_millis(10),
        }
    }

    /// Nothing the run made is left in the state folder.
    fn assert_clean(&self) {
        let left: Vec<_> = std::fs::read_dir(&self.state)
            .map(|d| d.map(|e| e.unwrap().file_name()).collect())
            .unwrap_or_default();
        let left: Vec<_> = left
            .into_iter()
            .filter(|n: &std::ffi::OsString| n.to_string_lossy().starts_with("oneoff-"))
            .collect();
        assert!(left.is_empty(), "left behind: {left:?}");
    }
}

fn denied(action: &str) -> Result<()> {
    Err(DeniedInSession::get_error(action))
}

#[test]
fn a_refused_login_runs_again_in_the_desktop_session_with_the_same_arguments() {
    let s = Setup::new("desk-login");
    let fake =
        Fake::new(|p| write_job_result(p, "signed in as Studio\n", "  Code: ABCD-1234\n", 0));
    let args = ["login", "--name", "Studio \"Mac\" <1> & co"];
    let d = s.desktop(&fake, &args);
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let step = d.step(
        "login",
        denied("read device_key from the Keychain"),
        &mut out,
        &mut err,
    );
    assert!(matches!(step, Step::Relaunched(0)), "{step:?}");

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
    assert_eq!(
        p.label,
        format!("dev.vitruvian.vrelay.oneoff.{}", std::process::id())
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
        let (mut out, mut err) = (Sink::default(), Sink::default());
        let step = d.step(
            command,
            denied("read tokens from the Keychain"),
            &mut out,
            &mut err,
        );
        assert!(matches!(step, Step::Relaunched(0)), "{command}: {step:?}");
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
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let step = d.step(
        "login",
        denied("read device_key from the Keychain"),
        &mut out,
        &mut err,
    );
    assert!(matches!(step, Step::Relaunched(1)), "{step:?}");
    assert!(err.text().ends_with("vrelay: the code expired\n"));
    assert!(fake
        .calls()
        .iter()
        .any(|c| c.starts_with("bootout gui/501/")));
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
            let end = std::time::Instant::now() + Duration::from_secs(20);
            while !seen.text().contains("Code: WXYZ") && std::time::Instant::now() < end {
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
    let step = d.step(
        "login",
        denied("read device_key from the Keychain"),
        &mut out,
        &mut err,
    );
    assert!(matches!(step, Step::Relaunched(0)), "{step:?}");
    assert_eq!(
        out.text(),
        "saw it\n",
        "the code was held back until the job ended"
    );
    s.assert_clean();
}

#[test]
fn the_job_never_relaunches_itself() {
    let s = Setup::new("desk-inside");
    let fake = Fake::new(|_| panic!("started a job"));
    let mut d = s.desktop(&fake, &["login"]);
    d.inside = true;
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let step = d.step(
        "login",
        denied("read device_key from the Keychain"),
        &mut out,
        &mut err,
    );
    match step {
        Step::Done(Err(e)) => assert!(secrets::is_session_denied(&e), "{e}"),
        other => panic!("{other:?}"),
    }
    assert!(fake.calls().is_empty(), "{:?}", fake.calls());
    assert!(err.text().is_empty());
    assert!(is_inside(Some("1")));
    assert!(!is_inside(None) && !is_inside(Some("")) && !is_inside(Some("0")));
}

#[test]
fn other_errors_and_successes_are_left_alone() {
    let s = Setup::new("desk-other");
    let fake = Fake::new(|_| panic!("started a job"));
    let d = s.desktop(&fake, &["login"]);
    let (mut out, mut err) = (Sink::default(), Sink::default());
    for result in [
        Err::<(), String>(
            "read tokens from the Keychain: locked; unlock your login Keychain and restart vrelay"
                .to_string(),
        ),
        Err("the code expired before it was approved".to_string()),
    ] {
        let want = result.clone();
        match d.step("login", result, &mut out, &mut err) {
            Step::Done(got) => assert_eq!(got, want),
            other => panic!("{other:?}"),
        }
    }
    assert!(matches!(
        d.step("login", Ok(7), &mut out, &mut err),
        Step::Done(Ok(7))
    ));
    assert!(fake.calls().is_empty());
}

#[test]
fn nobody_at_the_desktop_is_a_clear_error_and_nothing_is_started() {
    for command in ["login", "logout"] {
        let s = Setup::new(&format!("desk-nogui-{command}"));
        let mut fake = Fake::new(|_| panic!("started a job"));
        fake.gui = false;
        let d = s.desktop(&fake, &[command]);
        let (mut out, mut err) = (Sink::default(), Sink::default());
        let step = d.step(
            command,
            denied("read device_key from the Keychain"),
            &mut out,
            &mut err,
        );
        let Step::Unavailable(why) = step else {
            panic!("{step:?}")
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
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let step = d.step(
        "status",
        denied("read tokens from the Keychain"),
        &mut out,
        &mut err,
    );
    let Step::Unavailable(why) = step else {
        panic!("{step:?}")
    };
    assert!(
        why.contains("could not run `status` in your desktop session"),
        "{why}"
    );
    assert!(why.contains("Input/output error"), "{why}");
    // Never loaded, so nothing to boot out.
    assert!(!fake.calls().iter().any(|c| c.starts_with("bootout")));
    s.assert_clean();
}

#[test]
fn a_job_that_disappears_without_an_exit_code_is_an_error_and_is_cleaned_up() {
    let s = Setup::new("desk-vanish");
    // The job never writes an exit code, and is gone from launchd a moment
    // after it started.
    let loaded = Arc::new(Mutex::new(false));
    let flip = loaded.clone();
    let mut fake = Fake::new(move |p| {
        std::fs::write(&p.err_path, "vrelay: partial\n").unwrap();
        let flip = flip.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            *flip.lock().unwrap() = false;
        });
    });
    fake.loaded = loaded;
    let d = s.desktop(&fake, &["login"]);
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let step = d.step(
        "login",
        denied("read device_key from the Keychain"),
        &mut out,
        &mut err,
    );
    let Step::Unavailable(why) = step else {
        panic!("{step:?}")
    };
    assert!(why.contains("ended without saying how"), "{why}");
    assert!(
        err.text().contains("vrelay: partial"),
        "its last words are shown"
    );
    s.assert_clean();
}

#[test]
fn ctrl_c_stops_the_job_and_removes_everything_and_exits_as_a_signal_does() {
    let s = Setup::new("desk-sigint");
    // A job that runs until it is booted out.
    let fake = Fake::new(|p| std::fs::write(&p.err_path, "  Code: SLOW\n").unwrap());
    let d = s.desktop(&fake, &["login"]);
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let step = std::thread::scope(|sc| {
        sc.spawn(|| {
            std::thread::sleep(Duration::from_millis(100));
            s.signal.store(libc::SIGINT, Ordering::SeqCst);
        });
        d.step(
            "login",
            denied("read device_key from the Keychain"),
            &mut out,
            &mut err,
        )
    });
    assert!(matches!(step, Step::Relaunched(130)), "{step:?}");
    assert!(err.text().contains("Code: SLOW"));
    assert!(
        fake.calls()
            .iter()
            .any(|c| c.starts_with("bootout gui/501/")),
        "{:?}",
        fake.calls()
    );
    s.assert_clean();

    // SIGTERM (and SIGHUP, an SSH connection dropping) the same.
    for (sig, code) in [(libc::SIGTERM, 143), (libc::SIGHUP, 129)] {
        let s = Setup::new(&format!("desk-sig{sig}"));
        s.signal.store(sig, Ordering::SeqCst);
        let fake = Fake::new(|_| {});
        let d = s.desktop(&fake, &["login"]);
        let step = d.step("login", denied("x"), &mut out, &mut err);
        assert!(
            matches!(step, Step::Relaunched(c) if c == code),
            "{sig}: {step:?}"
        );
        assert!(fake.calls().iter().any(|c| c.starts_with("bootout")));
        s.assert_clean();
    }
}

#[test]
fn the_runs_files_are_private_and_new_every_time() {
    let s = Setup::new("desk-private");
    let fake = Fake::new(|p| write_job_result(p, "", "", 0));
    let d = s.desktop(&fake, &["status"]);
    let (mut out, mut err) = (Sink::default(), Sink::default());
    d.step("status", denied("x"), &mut out, &mut err);
    let modes = fake.modes.lock().unwrap().clone();
    assert_eq!(modes, [(0o700, 0o600)], "folder and plist modes");
    let p = fake.plists.lock().unwrap()[0].clone();
    assert!(p.folder().starts_with(&s.state));
    assert!(p
        .folder()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("oneoff-"));

    // A folder somebody made at the name it would take is never reused.
    let first = d.make_folder().unwrap();
    let second = d.make_folder().unwrap();
    assert_ne!(first, second);
    assert_eq!(
        std::fs::metadata(&first).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let taken = create_new_private(&first.join("x"), b"1");
    assert!(taken.is_ok());
    assert!(
        create_new_private(&first.join("x"), b"2").is_err(),
        "O_EXCL"
    );
    let _ = std::fs::remove_dir_all(&s.state);
}

fn spec<'a>(
    dir: &'a Path,
    args: &'a [String],
    env: &'a [(String, String)],
    exe: &'a Path,
) -> JobSpec<'a> {
    JobSpec {
        label: "dev.vitruvian.vrelay.oneoff.42",
        target: "gui/501/dev.vitruvian.vrelay.oneoff.42",
        folder: dir,
        exit_file: Path::new("/x/exit"),
        out_log: Path::new("/x/out.log"),
        err_log: Path::new("/x/err.log"),
        outer_pid: 42,
        launchctl: "/bin/launchctl",
        exe,
        args,
        env,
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

#[test]
fn the_plist_carries_exactly_the_arguments_given() {
    let dir = PathBuf::from("/s/oneoff-1");
    let args = awkward_args();
    let env = vec![
        ("VRELAY_X".to_string(), "a&b <c>".to_string()),
        (MARKER_ENV.to_string(), "1".to_string()),
    ];
    let exe = PathBuf::from("/Applications/My Tools/vrelay");
    let xml = job_plist(&spec(&dir, &args, &env, &exe)).unwrap();
    let p = parse_plist(&xml);
    let mut want = vec![exe.display().to_string()];
    want.extend(args.iter().cloned());
    assert_eq!(p.command(), want.as_slice());
    assert_eq!(p.argv[0..3], ["/bin/sh", "-c", SCRIPT]);
    assert_eq!(p.env, env);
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
    let env = vec![
        ("VRELAY_X".to_string(), "a&b <c>".to_string()),
        (MARKER_ENV.to_string(), "1".to_string()),
    ];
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
    assert_eq!(v["Label"], "dev.vitruvian.vrelay.oneoff.42");
    assert_eq!(v["RunAtLoad"], true);
    let _ = std::fs::remove_dir_all(&scratch);
}

#[test]
fn an_argument_a_plist_cannot_hold_is_refused_before_anything_starts() {
    let s = Setup::new("desk-ctrl");
    let fake = Fake::new(|_| panic!("started a job"));
    let d = s.desktop(&fake, &["login", "--name", "bell\u{7}"]);
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let step = d.step("login", denied("x"), &mut out, &mut err);
    let Step::Unavailable(why) = step else {
        panic!("{step:?}")
    };
    assert!(why.contains("a launchd job cannot carry"), "{why}");
    assert!(!fake.calls().iter().any(|c| c.starts_with("bootstrap")));
    s.assert_clean();
}

// What each command does when its own first Keychain read is refused, with
// the real code path up to that read.

#[test]
fn login_logout_and_status_hand_over_what_their_keychain_read_refused() {
    use crate::keys::load_or_create_in;
    use crate::state::clear_sign_in_with;
    let s = Setup::new("desk-real-paths");
    let fake = Fake::new(|p| write_job_result(p, "", "", 0));
    let (mut out, mut err) = (Sink::default(), Sink::default());

    // login: the device key is the first thing it reads.
    let r = load_or_create_in(&DeniedInSession).map(|_| ());
    let e = r.clone().unwrap_err();
    assert!(secrets::is_session_denied(&e), "{e}");
    assert!(!e.contains(secrets::KEYCHAIN_NEXT_STEP), "{e}");
    let d = s.desktop(&fake, &["login", "--name", "Studio"]);
    assert!(matches!(
        d.step("login", r, &mut out, &mut err),
        Step::Relaunched(0)
    ));

    // logout: nothing is removed before the refusal.
    let r = clear_sign_in_with(&s.state, &DeniedInSession).map(|_| ());
    assert!(secrets::is_session_denied(&r.clone().unwrap_err()));
    let d = s.desktop(&fake, &["logout"]);
    assert!(matches!(
        d.step("logout", r, &mut out, &mut err),
        Step::Relaunched(0)
    ));

    // status: the sign-in cannot be read.
    let crate::status::SignIn::Unknown(why) = crate::status::sign_in_state(&DeniedInSession) else {
        panic!("not unknown")
    };
    let d = s.desktop(&fake, &["status"]);
    assert!(matches!(
        d.step("status", Err::<(), _>(why), &mut out, &mut err),
        Step::Relaunched(0)
    ));

    let ran: Vec<Vec<String>> = fake
        .plists
        .lock()
        .unwrap()
        .iter()
        .map(|p| p.command()[1..].to_vec())
        .collect();
    assert_eq!(
        ran,
        [
            vec!["login", "--name", "Studio"],
            vec!["logout"],
            vec!["status"]
        ]
    );
    let _ = std::fs::remove_dir_all(&s.state);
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
        std::fs::write(
            &fake_launchctl,
            format!(
                "#!/bin/sh\necho \"$@\" >> {}/launchctl.calls\n",
                dir.display()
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
    assert_eq!(read_exit(&w.dir.join("job/exit")), Some(7));
    assert!(!w.dir.join("job/exit.tmp").exists());
    // The command that started it was alive throughout: no launchctl call.
    assert!(!w.dir.join("launchctl.calls").exists());
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn the_wrapper_stops_the_command_and_the_job_when_the_command_that_started_it_is_gone() {
    let w = Wrapper::new("desk-wrap-orphan");
    // A pid that is certainly gone: a child that has finished and been reaped.
    let mut gone = std::process::Command::new("/usr/bin/true").spawn().unwrap();
    let gone_pid = gone.id();
    gone.wait().unwrap();
    let pidfile = w.dir.join("child.pid");
    let started = std::time::Instant::now();
    let status = w
        .command(
            gone_pid,
            &[
                "/bin/sh",
                "-c",
                &format!("echo $$ > {}; exec /bin/sleep 60", pidfile.display()),
            ],
        )
        .status()
        .unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "waited for the command"
    );
    // It ended as a signalled command does, and the folder is gone.
    assert_eq!(status.code(), Some(143), "{status:?}");
    assert!(
        !w.dir.join("job").exists(),
        "the job's folder is still there"
    );
    let calls = std::fs::read_to_string(w.dir.join("launchctl.calls")).unwrap();
    assert_eq!(
        calls.trim(),
        "bootout gui/501/dev.vitruvian.vrelay.oneoff.1"
    );
    let pid: i32 = std::fs::read_to_string(&pidfile)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    // SAFETY: signal 0 only asks whether the process exists.
    assert_ne!(
        unsafe { libc::kill(pid, 0) },
        0,
        "the command is still running"
    );
    let _ = std::fs::remove_dir_all(&w.dir);
}
