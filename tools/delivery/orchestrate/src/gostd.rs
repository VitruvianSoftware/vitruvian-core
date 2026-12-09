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

//! The pieces of Go's standard library whose exact output the orchestrator's
//! messages depend on: strconv.Quote, path.Clean/Join/Base, error texts from
//! os and os/exec, and exec.LookPath. Each one copies Go's behaviour so that
//! a reason string in the manifest reads the same as the Go binary's.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

pub use vitruvian_gocompat::gostd::{
    base, clean, errno_text, exit_status_string, getwd, is_print_char as is_print, join,
    path_error, push_escaped_rune as quote_rune, quote,
};

/// os.ReadFile, with Go's error texts ("open ..." / "read ...").
pub fn read_file(path: &str) -> Result<Vec<u8>, String> {
    vitruvian_gocompat::gostd::read_file(path).map_err(|(m, _)| m)
}

/// A process to run the way os/exec runs one: the name resolved against
/// $PATH unless it contains a slash, argv[0] the name as given, an exactly
/// specified environment, stdin from /dev/null, and Go's error texts.
pub struct GoCmd {
    pub cmd: Command,
    path: String,
    dir: String,
}

impl GoCmd {
    pub fn new(
        name: &str,
        args: &[String],
        dir: &str,
        env: &[(OsString, OsString)],
    ) -> Result<GoCmd, String> {
        if name.is_empty() {
            return Err("exec: no command".to_string());
        }
        let (mut cmd, path) = if base(name) == name {
            let p = vitruvian_gocompat::goexec::look_path(name.as_bytes())
                .map_err(|e| String::from_utf8_lossy(&e.go_string()).into_owned())?;
            let p = PathBuf::from(OsString::from_vec(p));
            let ps = p.to_string_lossy().into_owned();
            let mut c = Command::new(&p);
            c.arg0(name);
            (c, ps)
        } else {
            (Command::new(name), name.to_string())
        };
        cmd.args(args);
        if !dir.is_empty() {
            cmd.current_dir(dir);
        }
        cmd.env_clear();
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.stdin(std::process::Stdio::null());
        Ok(GoCmd {
            cmd,
            path,
            dir: dir.to_string(),
        })
    }

    /// The error Start() would return for a spawn failure.
    pub fn spawn_error(&self, e: &io::Error) -> String {
        path_error("fork/exec", &self.path, e)
    }

    /// Go stats Dir before forking, so a missing one reads "chdir ...".
    pub fn check_dir(&self) -> Result<(), String> {
        if self.dir.is_empty() {
            return Ok(());
        }
        fs::metadata(&self.dir)
            .map(|_| ())
            .map_err(|e| path_error("chdir", &self.dir, &e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_matches_strconv() {
        assert_eq!(quote("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(quote("\n\t\x00\x7f"), "\"\\n\\t\\x00\\x7f\"");
        assert_eq!(quote("é\u{a0}\u{200b}"), "\"é\\u00a0\\u200b\"");
        assert_eq!(quote("\u{10fffd}"), "\"\\U0010fffd\"");
    }

    #[test]
    fn path_helpers_match_go() {
        assert_eq!(clean(""), ".");
        assert_eq!(clean("a//b/./c/.."), "a/b");
        assert_eq!(clean("/../a"), "/a");
        assert_eq!(clean("../../a"), "../../a");
        assert_eq!(join(&["", ""]), "");
        assert_eq!(
            join(&["repo//x", "y.delivery.json"]),
            "repo/x/y.delivery.json"
        );
        assert_eq!(base(""), ".");
        assert_eq!(base("///"), "/");
        assert_eq!(base("a/b/"), "b");
    }

    #[test]
    fn errno_text_is_go_shaped() {
        let e = io::Error::from_raw_os_error(2);
        assert_eq!(errno_text(&e), "no such file or directory");
    }
}
