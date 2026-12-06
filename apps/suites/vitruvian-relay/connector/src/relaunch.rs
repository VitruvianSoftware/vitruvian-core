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

//! What `vrelay login`, `logout` and `status` do when the login Keychain
//! refuses this session (an SSH login): run in the desktop session instead
//! (`desktop.rs`). This is the part `main.rs` calls, with the secret store,
//! the desktop and the streams handed in, so it is tested with fakes.

use std::io::Write;
use std::path::Path;

use crate::desktop::{Desktop, Relaunch};
use crate::secrets::SecretStore;
use crate::status::{render_for, sign_in_state, SignIn};
use crate::Result;

/// What `login` or `logout` came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The command's own result (it ran here, or could not run anywhere: the
    /// error says why).
    Result(Result<()>),
    /// It ran in the desktop session; exit with this code.
    Exit(i32),
}

/// Runs `run` (`login` or `logout`). If it fails and `store` says the
/// Keychain refused this session, runs `command` in the desktop session
/// instead. `desktop` is only made if that is needed.
pub fn run_command<'a>(
    command: &str,
    store: &dyn SecretStore,
    desktop: impl FnOnce() -> Result<Desktop<'a>>,
    run: impl FnOnce() -> Result<()>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Outcome {
    let result = run();
    if result.is_ok() || !store.session_refused() {
        return Outcome::Result(result);
    }
    let desktop = match desktop() {
        Ok(d) => d,
        Err(e) => return Outcome::Result(Err(e)),
    };
    match desktop.relaunch(command, out, err) {
        // The job's own refusal is the error to show.
        Relaunch::Inside => Outcome::Result(result),
        Relaunch::Exit(code) => Outcome::Exit(code),
        Relaunch::Unavailable(why) => Outcome::Result(Err(why)),
    }
}

/// `vrelay status`: prints it to `out` and returns the exit code. If the
/// sign-in cannot be read because the Keychain refused this session, the
/// command runs in the desktop session instead and its output and exit code
/// are the result. Failing that, the report says the sign-in is unknown (it
/// is never "signed out"), and the exit code is 1.
pub fn status<'a>(
    dir: &Path,
    now: u64,
    store: &dyn SecretStore,
    desktop: impl FnOnce() -> Result<Desktop<'a>>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let sign_in = sign_in_state(store);
    if matches!(&sign_in, SignIn::Unknown(e) if e.is_session_refused()) {
        match desktop().map(|d| d.relaunch("status", out, err)) {
            Ok(Relaunch::Exit(code)) => return code,
            Ok(Relaunch::Unavailable(why)) | Err(why) => {
                let _ = writeln!(err, "vrelay: {why}");
            }
            Ok(Relaunch::Inside) => {}
        }
    }
    let _ = write!(out, "{}", render_for(dir, now, &sign_in));
    let _ = out.flush();
    match sign_in {
        SignIn::Unknown(_) => 1,
        _ => 0,
    }
}

#[cfg(test)]
#[path = "relaunch_tests.rs"]
mod tests;
