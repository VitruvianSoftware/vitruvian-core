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

//! The environment variables and working directory a script reads, passed in
//! rather than read from the process, so unit tests can give their own.
//!
//! Rust runs a crate's unit tests as threads of one process, and the
//! environment and working directory belong to the whole process. A test that
//! changes them (to put fake tools first on `PATH`, say) changes them under
//! every other test running at the same time, and those tests fail now and
//! then. A script that takes a [`ScriptEnv`] reads [`ScriptEnv::process`] in
//! the real program and a [`ScriptEnv::given`] set in its tests, and nothing
//! about the process changes.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The environment variables and working directory a script reads, and hands
/// to the tools it starts.
///
/// [`ScriptEnv::process`] is this process's own, exactly as if the script read
/// them directly. [`ScriptEnv::given`] and [`ScriptEnv::given_in`] are a
/// private set for tests.
#[derive(Debug, Clone)]
pub struct ScriptEnv {
    /// `None`: this process's own environment and working directory.
    given: Option<Given>,
}

#[derive(Debug, Clone)]
struct Given {
    vars: HashMap<String, OsString>,
    /// `None`: this process's working directory.
    cwd: Option<PathBuf>,
}

impl ScriptEnv {
    /// This process's environment and working directory.
    pub fn process() -> Self {
        ScriptEnv { given: None }
    }

    /// Exactly these variables, nothing from this process, in this process's
    /// working directory. Tools started through [`ScriptEnv::command`] get the
    /// same variables.
    pub fn given<K, V>(vars: impl IntoIterator<Item = (K, V)>) -> Self
    where
        K: Into<String>,
        V: Into<OsString>,
    {
        ScriptEnv {
            given: Some(Given {
                vars: vars
                    .into_iter()
                    .map(|(k, v)| (k.into(), v.into()))
                    .collect(),
                cwd: None,
            }),
        }
    }

    /// Exactly these variables and this working directory. The working
    /// directory is where [`ScriptEnv::path`] takes a relative path from, and
    /// where tools started through [`ScriptEnv::command`] run.
    pub fn given_in<K, V>(vars: impl IntoIterator<Item = (K, V)>, cwd: impl Into<PathBuf>) -> Self
    where
        K: Into<String>,
        V: Into<OsString>,
    {
        let mut env = ScriptEnv::given(vars);
        if let Some(g) = env.given.as_mut() {
            g.cwd = Some(cwd.into());
        }
        env
    }

    /// The variable `key`, as `std::env::var_os` gives it.
    pub fn var_os(&self, key: &str) -> Option<OsString> {
        match &self.given {
            None => std::env::var_os(key),
            Some(g) => g.vars.get(key).cloned(),
        }
    }

    /// The variable `key` when it is set and valid Unicode, as
    /// `std::env::var(key).ok()` gives it.
    pub fn var(&self, key: &str) -> Option<String> {
        self.var_os(key).and_then(|v| v.into_string().ok())
    }

    /// `path`, with a relative one taken from the given working directory.
    /// Without one it is `path` unchanged: the system takes it from this
    /// process's working directory already.
    pub fn path(&self, path: impl AsRef<Path>) -> PathBuf {
        match self.given.as_ref().and_then(|g| g.cwd.as_ref()) {
            Some(cwd) => cwd.join(path),
            None => path.as_ref().to_path_buf(),
        }
    }

    /// A command to start `program`. Given variables are the child's whole
    /// environment, and their `PATH` is where a bare program name is looked
    /// up; a given working directory is the child's. For this process the
    /// child inherits both, as any `Command` does.
    pub fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let mut cmd = Command::new(program);
        if let Some(g) = &self.given {
            cmd.env_clear().envs(&g.vars);
            if let Some(cwd) = &g.cwd {
                cmd.current_dir(cwd);
            }
        }
        cmd
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn given_variables_are_the_only_ones() {
        let env = ScriptEnv::given([("ONLY_THIS", "yes")]);
        assert_eq!(env.var("ONLY_THIS").as_deref(), Some("yes"));
        // PATH is set for any test process, but not in a given set without it.
        assert!(std::env::var_os("PATH").is_some());
        assert_eq!(env.var_os("PATH"), None);
        assert_eq!(env.var("PATH"), None);
    }

    #[test]
    fn process_reads_this_processs_environment() {
        let env = ScriptEnv::process();
        assert_eq!(env.var_os("PATH"), std::env::var_os("PATH"));
        assert_eq!(env.var("HOME"), std::env::var("HOME").ok());
    }

    #[test]
    fn var_is_none_for_a_value_that_is_not_unicode() {
        use std::os::unix::ffi::OsStringExt;
        let bad = OsString::from_vec(vec![0x66, 0x6f, 0x80]);
        let env = ScriptEnv::given([("BAD", bad.clone())]);
        assert_eq!(env.var_os("BAD"), Some(bad));
        assert_eq!(env.var("BAD"), None);
    }

    #[test]
    fn path_is_taken_from_the_given_directory_only_when_there_is_one() {
        let in_dir = ScriptEnv::given_in(Vec::<(String, String)>::new(), "/base");
        assert_eq!(in_dir.path("a/b"), PathBuf::from("/base/a/b"));
        assert_eq!(in_dir.path("/abs"), PathBuf::from("/abs"));
        let no_dir = ScriptEnv::given(Vec::<(String, String)>::new());
        assert_eq!(no_dir.path("a/b"), PathBuf::from("a/b"));
        assert_eq!(ScriptEnv::process().path("a/b"), PathBuf::from("a/b"));
    }

    #[test]
    fn a_child_gets_exactly_the_given_variables_and_directory() {
        let dir = std::env::temp_dir().join(format!("script_env_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let env = ScriptEnv::given_in(
            [
                ("PATH", std::env::var_os("PATH").unwrap()),
                ("SCRIPT_ENV_MARK", OsString::from("given")),
            ],
            &dir,
        );
        let out = env
            .command("sh")
            .args([
                "-c",
                "printf '%s|%s|%s' \"$SCRIPT_ENV_MARK\" \"${HOME-unset}\" \"$(pwd -P)\"",
            ])
            .output()
            .unwrap();
        assert!(out.status.success());
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            format!("given|unset|{}", dir.display())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bare_program_is_looked_up_on_the_given_path() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("script_env_path_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("script-env-fake-tool");
        std::fs::write(&fake, "#!/bin/sh\necho fake\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();

        let env = ScriptEnv::given([("PATH", dir.as_os_str().to_owned())]);
        let out = env.command("script-env-fake-tool").output().unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap(), "fake\n");
        // This process's PATH does not have it.
        assert!(ScriptEnv::process()
            .command("script-env-fake-tool")
            .output()
            .is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
