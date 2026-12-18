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

//! One agent acts on this computer at a time (Freefall's `safety/acting.py`).
//!
//! A run that posts real input holds an exclusive lock on a file at a fixed
//! path in the user's home. Another run that would act while it is held
//! refuses to start: two agents typing into one screen fight over it, and a
//! model that types an agent's command into a terminal cannot start a second
//! agent behind the first one's back.
//!
//! The lock is `flock` on the open file, so a run that crashes or is killed
//! lets go at once. Pilot takes Freefall's own lock file
//! (`~/.freefall/acting.lock`), so a Freefall install and Pilot on one Mac
//! exclude each other too: they share the screen, not just a brand.
//!
//! Dry-run and Guide never post input, so they never take it; the session
//! takes it for a mode that does.

use std::fs::{DirBuilder, File, OpenOptions};
use std::path::{Path, PathBuf};

/// Freefall's `MESSAGE`, naming both agents that share the lock.
pub const BUSY: &str = "Another agent (Vitruvian Pilot or Freefall) is acting on this computer. \
Stop it first (Esc twice, or Stop in the app), then try again.";

/// Why a run may not act.
#[derive(Debug, Clone, PartialEq)]
pub enum ActingError {
    /// Another run holds the lock (`AgentActing`).
    Busy,
    /// The lock file cannot be made or opened (`LockUnavailable`): the run
    /// refuses, since it could not tell whether another one acts. The text
    /// is the OS's reason ("Not a directory").
    Unavailable(String),
}

impl ActingError {
    /// The `error` event's code (`acting_code`).
    pub fn code(&self) -> &'static str {
        match self {
            ActingError::Busy => "agent_acting",
            ActingError::Unavailable(_) => "acting_lock",
        }
    }

    /// What the user is told.
    pub fn message(&self) -> String {
        match self {
            ActingError::Busy => BUSY.into(),
            ActingError::Unavailable(why) => format!(
                "Vitruvian Pilot cannot create its acting lock ({why}), so it will not act. \
                 Check that your home folder is writable, then try again."
            ),
        }
    }
}

/// Held while a run acts; dropping it (closing the file) lets go.
#[derive(Debug)]
pub struct ActingLock {
    _file: File,
}

/// `lock_path`: fixed per user, under `home`.
pub fn lock_path(home: &Path) -> PathBuf {
    home.join(".freefall").join("acting.lock")
}

/// The OS's reason without Rust's " (os error N)" suffix: Python's `strerror`.
fn strerror(e: &std::io::Error) -> String {
    let text = e.to_string();
    match text.find(" (os error ") {
        Some(at) => text[..at].to_string(),
        None => text,
    }
}

/// `acting()`: take the lock under `home`, or say why not.
pub fn acting_at(home: &Path) -> Result<ActingLock, ActingError> {
    let path = lock_path(home);
    let unavailable = |e: std::io::Error| ActingError::Unavailable(strerror(&e));
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        let dir = path.parent().expect("the lock has a folder");
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(unavailable)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&path)
            .map_err(unavailable)?;
        // SAFETY: flock on a file descriptor this function owns.
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc != 0 {
            let e = std::io::Error::last_os_error();
            return Err(if e.raw_os_error() == Some(libc::EWOULDBLOCK) {
                ActingError::Busy
            } else {
                unavailable(e)
            });
        }
        Ok(ActingLock { _file: file })
    }
    #[cfg(not(unix))]
    {
        // Pilot runs on macOS. With no flock here the lock could not tell
        // whether another run acts, so it refuses rather than guess.
        let _ = (DirBuilder::new(), OpenOptions::new(), unavailable);
        Err(ActingError::Unavailable(
            "no file lock on this system".into(),
        ))
    }
}

/// `acting()` in the user's home ($HOME).
pub fn acting() -> Result<ActingLock, ActingError> {
    match std::env::var_os("HOME") {
        Some(home) if !home.is_empty() => acting_at(Path::new(&home)),
        _ => Err(ActingError::Unavailable("no home folder".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pilot-acting-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn one_holder_at_a_time() {
        let home = scratch("one");
        let held = acting_at(&home).expect("the first run takes it");
        assert_eq!(acting_at(&home).unwrap_err(), ActingError::Busy);
        drop(held);
        assert!(acting_at(&home).is_ok(), "letting go frees it");
    }

    #[test]
    fn codes() {
        assert_eq!(ActingError::Busy.code(), "agent_acting");
        assert_eq!(ActingError::Unavailable("x".into()).code(), "acting_lock");
    }
}
