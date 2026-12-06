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

//! `login`, `logout` and `status` when the Keychain refuses the session, as
//! `main.rs` runs them: the real code up to the refused read, a store that
//! refuses as an SSH session does, and a fake `launchctl`. Nothing here
//! reaches the real launchd or Keychain.

use super::*;
use crate::desktop::tests::{write_job_result, Fake, Setup, Sink};
use crate::desktop::MARKER_ENV;
use crate::keys::load_or_create_in;
use crate::secrets::{DeniedInSession, FileSecrets, SecretError, DEVICE_KEY, TOKENS};
use crate::state::{clear_sign_in_with, status_path, test_dir, write_private};
use std::sync::Arc;

fn desktop_of<'a>(d: Desktop<'a>) -> impl FnOnce() -> Result<Desktop<'a>> {
    move || Ok(d)
}

/// The first Keychain read `login` makes.
fn login_step(store: &dyn SecretStore) -> Result<()> {
    load_or_create_in(store).map(|_| ())
}

#[test]
fn a_refused_login_runs_in_the_desktop_session_with_its_arguments() {
    let s = Setup::new("rel-login");
    let fake = Fake::new(|p| write_job_result(p, "signed in\n", "  Code: ABCD\n", 0));
    let d = s.desktop(&fake, &["login", "--name", "Studio Mac"]);
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let o = run_command(
        "login",
        &DeniedInSession,
        desktop_of(d),
        || login_step(&DeniedInSession),
        &mut out,
        &mut err,
    );
    assert_eq!(o, Outcome::Exit(0));
    assert_eq!(
        fake.plists.lock().unwrap()[0].command()[1..],
        ["login", "--name", "Studio Mac"]
    );
    assert_eq!(out.text(), "signed in\n");
    assert!(err.text().ends_with("  Code: ABCD\n"), "{}", err.text());
    s.assert_clean();
}

#[test]
fn a_refused_logout_runs_in_the_desktop_session_and_changes_nothing_here() {
    let s = Setup::new("rel-logout");
    let fake = Fake::new(|p| write_job_result(p, "Signed out.\n", "", 0));
    let d = s.desktop(&fake, &["logout"]);
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let dir = test_dir("rel-logout-state");
    let o = run_command(
        "logout",
        &DeniedInSession,
        desktop_of(d),
        || clear_sign_in_with(&dir, &DeniedInSession).map(|_| ()),
        &mut out,
        &mut err,
    );
    assert_eq!(o, Outcome::Exit(0));
    assert_eq!(out.text(), "Signed out.\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Stale `token.json` and `device.key` beside a Keychain that refuses this
/// session: `logout` must not delete them, say "Signed out" and stop there
/// (the Keychain's sign-in and the running link would stay alive).
#[test]
fn stale_files_beside_a_refusing_keychain_do_not_make_logout_say_signed_out() {
    let s = Setup::new("rel-stale");
    let dir = test_dir("rel-stale-state");
    let files = FileSecrets::new(&dir);
    files.set(TOKENS, b"stale").unwrap();
    files.set(DEVICE_KEY, &[9; 32]).unwrap();
    // The store as `for_dir` opens it: the files do not stand in.
    let store = crate::secrets::open_with(Arc::new(DeniedInSession), &dir, &|_| {});
    let fake = Fake::new(|p| write_job_result(p, "Signed out.\n", "", 0));
    let d = s.desktop(&fake, &["logout"]);
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let o = run_command(
        "logout",
        &*store,
        desktop_of(d),
        || {
            let removed = clear_sign_in_with(&dir, &*store)?;
            println!(
                "{}",
                if removed {
                    "Signed out."
                } else {
                    "Already signed out."
                }
            );
            Ok(())
        },
        &mut out,
        &mut err,
    );
    // The relaunch was asked for, and the stale files are still there.
    assert_eq!(o, Outcome::Exit(0), "{o:?}");
    assert_eq!(fake.plists.lock().unwrap().len(), 1);
    assert_eq!(files.get(TOKENS).unwrap(), Some(b"stale".to_vec()));
    assert_eq!(files.get(DEVICE_KEY).unwrap(), Some(vec![9; 32]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nothing_is_relaunched_for_other_errors_or_for_success() {
    let s = Setup::new("rel-other");
    let fake = Fake::new(|_| panic!("started a job"));
    let dir = test_dir("rel-other-state");
    let files = FileSecrets::new(&dir);
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let made = std::cell::Cell::new(false);
    let desktop = || {
        made.set(true);
        Ok(s.desktop(&fake, &["login"]))
    };
    // The code expired, say: not the Keychain.
    let o = run_command(
        "login",
        &files,
        desktop,
        || Err("the code expired before it was approved".into()),
        &mut out,
        &mut err,
    );
    assert_eq!(
        o,
        Outcome::Result(Err("the code expired before it was approved".into()))
    );
    let o = run_command(
        "login",
        &files,
        || unreachable!(),
        || Ok(()),
        &mut out,
        &mut err,
    );
    assert_eq!(o, Outcome::Result(Ok(())));
    assert!(!made.get(), "made a desktop it had no use for");
    assert!(fake.calls().is_empty());
    // A message that says what the refusal says, from something that is not
    // the Keychain: still not it.
    let o = run_command(
        "login",
        &files,
        || unreachable!(),
        || Err(crate::secrets::KEYCHAIN_NOT_IN_SESSION.to_string()),
        &mut out,
        &mut err,
    );
    assert!(matches!(o, Outcome::Result(Err(_))), "{o:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inside_the_job_a_refusal_is_the_error_and_nothing_is_started() {
    let s = Setup::new("rel-inside");
    let fake = Fake::new(|_| panic!("started a job"));
    let mut d = s.desktop(&fake, &["login"]);
    d.inside = true;
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let o = run_command(
        "login",
        &DeniedInSession,
        desktop_of(d),
        || login_step(&DeniedInSession),
        &mut out,
        &mut err,
    );
    let Outcome::Result(Err(e)) = o else {
        panic!("{o:?}")
    };
    assert!(e.contains("can't use the login Keychain"), "{e}");
    assert!(fake.calls().is_empty());
}

#[test]
fn nobody_at_the_desktop_makes_login_and_logout_fail_with_the_reason() {
    for command in ["login", "logout"] {
        let s = Setup::new(&format!("rel-nogui-{command}"));
        let mut fake = Fake::new(|_| panic!("started a job"));
        fake.gui = false;
        let d = s.desktop(&fake, &[command]);
        let (mut out, mut err) = (Sink::default(), Sink::default());
        let o = run_command(
            command,
            &DeniedInSession,
            desktop_of(d),
            || login_step(&DeniedInSession),
            &mut out,
            &mut err,
        );
        let Outcome::Result(Err(e)) = o else {
            panic!("{o:?}")
        };
        assert!(
            e.contains("nobody is logged in at this Mac's desktop"),
            "{e}"
        );
        assert!(out.text().is_empty() && err.text().is_empty());
    }
}

#[test]
fn a_desktop_that_cannot_be_made_is_the_error() {
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let o = run_command(
        "login",
        &DeniedInSession,
        || Err("find vrelay's own path: gone".into()),
        || login_step(&DeniedInSession),
        &mut out,
        &mut err,
    );
    assert_eq!(
        o,
        Outcome::Result(Err("find vrelay's own path: gone".into()))
    );
}

// status

fn connected(dir: &Path) {
    write_private(
        &status_path(dir),
        format!(
            r#"{{"state":"connected","updated_unix":{0},"last_pong_unix":{0}}}"#,
            1000
        )
        .as_bytes(),
    )
    .unwrap();
}

#[test]
fn status_runs_in_the_desktop_session_when_this_one_cannot_read_the_keychain() {
    let s = Setup::new("rel-status");
    let fake = Fake::new(|p| write_job_result(p, "Sign-in:  signed in\n", "", 0));
    let d = s.desktop(&fake, &["status"]);
    let dir = test_dir("rel-status-state");
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let code = status(
        &dir,
        1000,
        &DeniedInSession,
        desktop_of(d),
        &mut out,
        &mut err,
    );
    assert_eq!(code, 0);
    // What the job printed, and not a report of this session's own.
    assert_eq!(out.text(), "Sign-in:  signed in\n");
    assert_eq!(fake.plists.lock().unwrap()[0].command()[1..], ["status"]);
    s.assert_clean();
    // The job's exit code is the command's.
    let fake = Fake::new(|p| write_job_result(p, "x\n", "", 4));
    let d = s.desktop(&fake, &["status"]);
    let code = status(
        &dir,
        1000,
        &DeniedInSession,
        desktop_of(d),
        &mut Sink::default(),
        &mut Sink::default(),
    );
    assert_eq!(code, 4);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn status_without_a_desktop_says_unknown_never_signed_out_and_exits_non_zero() {
    let s = Setup::new("rel-status-nogui");
    let mut fake = Fake::new(|_| panic!("started a job"));
    fake.gui = false;
    let d = s.desktop(&fake, &["status"]);
    let dir = test_dir("rel-status-nogui-state");
    connected(&dir);
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let code = status(
        &dir,
        1000,
        &DeniedInSession,
        desktop_of(d),
        &mut out,
        &mut err,
    );
    assert_eq!(code, 1);
    let o = out.text();
    assert!(
        o.contains("Sign-in:  unknown (this session can't read the login Keychain)\n"),
        "{o}"
    );
    assert!(
        o.contains(
            "the running vrelay is connected, so as far as it is concerned you are signed in"
        ),
        "{o}"
    );
    assert!(!o.contains("signed out"), "{o}");
    // Why, on stderr.
    assert!(
        err.text()
            .contains("nobody is logged in at this Mac's desktop"),
        "{}",
        err.text()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn status_whose_job_cannot_start_or_whose_desktop_is_not_made_is_unknown_too() {
    let dir = test_dir("rel-status-fail-state");
    let s = Setup::new("rel-status-fail");
    let mut fake = Fake::new(|_| panic!("started a job"));
    fake.bootstrap_error = Some("launchctl bootstrap failed (exit status: 5)".into());
    let d = s.desktop(&fake, &["status"]);
    let (mut out, mut err) = (Sink::default(), Sink::default());
    assert_eq!(
        status(
            &dir,
            1000,
            &DeniedInSession,
            desktop_of(d),
            &mut out,
            &mut err
        ),
        1
    );
    assert!(out.text().contains("Sign-in:  unknown"), "{}", out.text());
    assert!(
        err.text().contains("could not run `status`"),
        "{}",
        err.text()
    );

    let (mut out, mut err) = (Sink::default(), Sink::default());
    let code = status(
        &dir,
        1000,
        &DeniedInSession,
        || Err("find vrelay's own path".into()),
        &mut out,
        &mut err,
    );
    assert_eq!(code, 1);
    assert!(out.text().contains("Sign-in:  unknown"));
    assert!(err.text().contains("find vrelay's own path"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn status_is_left_alone_when_the_sign_in_can_be_read_and_inside_the_job() {
    let s = Setup::new("rel-status-readable");
    let fake = Fake::new(|_| panic!("started a job"));
    let dir = test_dir("rel-status-readable-state");
    // Readable, and signed out: exit 0, no relaunch.
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let code = status(
        &dir,
        1000,
        &FileSecrets::new(&dir),
        || Ok(s.desktop(&fake, &["status"])),
        &mut out,
        &mut err,
    );
    assert_eq!(code, 0);
    assert!(
        out.text()
            .contains("Sign-in:  signed out (run `vrelay login`)"),
        "{}",
        out.text()
    );
    assert!(err.text().is_empty());

    // Another failure (a locked Keychain): unknown with its reason, no relaunch.
    struct Locked;
    impl SecretStore for Locked {
        fn get(&self, _: &str) -> std::result::Result<Option<Vec<u8>>, SecretError> {
            Err(SecretError::new("read tokens from the Keychain: locked"))
        }
        fn set(&self, _: &str, _: &[u8]) -> std::result::Result<(), SecretError> {
            unreachable!()
        }
        fn delete(&self, _: &str) -> std::result::Result<(), SecretError> {
            unreachable!()
        }
    }
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let code = status(
        &dir,
        1000,
        &Locked,
        || Ok(s.desktop(&fake, &["status"])),
        &mut out,
        &mut err,
    );
    assert_eq!(code, 1);
    assert!(out
        .text()
        .contains("Sign-in:  unknown (read tokens from the Keychain: locked)"));

    // Inside the job, a refusal is reported, not relaunched.
    let mut d = s.desktop(&fake, &["status"]);
    d.inside = true;
    let (mut out, mut err) = (Sink::default(), Sink::default());
    let code = status(
        &dir,
        1000,
        &DeniedInSession,
        desktop_of(d),
        &mut out,
        &mut err,
    );
    assert_eq!(code, 1);
    assert!(out.text().contains("Sign-in:  unknown"));
    assert!(fake.calls().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = MARKER_ENV;
}
