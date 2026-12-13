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

use std::cmp::Ordering as CmpOrdering;
use std::ffi::{CStr, OsStr, OsString};
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::os::raw::{c_char, c_void};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

const TIDY_SH_SOURCE: &str = r#"#!/usr/bin/env bash
# Copyright (c) 2026 VitruvianSoftware
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in
# all copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.
# tidy.sh — keep the `replace`-coupled Go modules' pins in sync.
#
#   bazel run //tools/gomod:tidy     # fix:   rewrite go.mod/go.sum in place
#   bazel run //tools/gomod:check    # gate:  report drift, change nothing
#
# WHY THIS EXISTS — the example modules duplicate the library's dep graph:
#   Every module under pulumi/examples/go-foundation consumes the library
#   through a `replace` to a LOCAL PATH, but still carries its own full pin of
#   the library's transitive graph (`google.golang.org/grpc v1.80.0 // indirect`
#   and friends) in its own go.mod/go.sum.
#
#   Nothing keeps those two copies in step. Dependabot tidies ONLY the module it
#   bumps -- it cannot see across a `replace` edge -- so bumping a library leaves
#   every example that consumes it unbuildable. That is not hypothetical: PRs
#   #1166/#1175/#1179 (grpc 1.80.0 -> 1.82.1) each red-lined `example-build`
#   this way, and the error the developer actually saw was:
#
#       go: updates to go.mod needed; to update it:
#           go mod tidy
#
#   -- which names no module, no dependency, and no PR. Three separate bumps
#   were diagnosed from scratch before the shared cause was obvious.
#
# WHAT THIS FIXES, AND WHAT IT DOES NOT:
#   This is the GATE, not the cure. It cannot stop a bump from desyncing the
#   examples; it makes the desync fail EARLY and LEGIBLY, against the module and
#   the diff that caused it, with the exact command that fixes it. The
#   complementary half lives in .github/dependabot.yml, which groups the library
#   and example directories into one update so a shared dependency moves on both
#   sides in the same PR -- that reduces how often this gate fires, but grouping
#   only covers deps that ALREADY exist in both go.mods, so it can never be the
#   whole answer. Hence both.
#
# WHY `go mod tidy -diff` AND NOT tidy-then-`git diff`:
#   -diff (Go 1.23+) computes the necessary changes and exits non-zero WITHOUT
#   writing. The tidy-then-diff alternative mutates the tree inside a required
#   check -- exactly the failure mode tools/osv-scan/osv-scan.sh documents at
#   length (a gate that rewrites go.work.sum corrupts the checkout it is
#   inspecting and reddens tidy-check two jobs later). Check mode here is
#   read-only by construction, not by convention.
#
# GOWORK=off, deliberately:
#   Same reason the rest of this repo's Go CI sets it. In workspace mode `go mod
#   tidy` resolves against the workspace, not the module's own requirements, so
#   it would compute a DIFFERENT (and wrong) answer than the standalone `go
#   build` that example-build runs -- and could normalise go.work.sum as a side
#   effect. The examples are also copybara-exported as standalone modules, so
#   the standalone resolution is the only one that matches how they ship.
set -euo pipefail

"#;

extern "C" {
    fn setlocale(category: i32, locale: *const c_char) -> *mut c_char;
    fn strcoll(s1: *const c_char, s2: *const c_char) -> i32;
    fn signal(sig: i32, handler: usize) -> usize;
    fn strerror(errnum: i32) -> *const c_char;
    fn access(path: *const c_char, amode: i32) -> i32;
    fn write(fd: i32, buf: *const c_void, count: usize) -> isize;
}

#[cfg(target_os = "macos")]
const LC_ALL: i32 = 0;
#[cfg(not(target_os = "macos"))]
const LC_ALL: i32 = 6;

const SIGPIPE: i32 = 13;
const SIG_IGN: usize = 1;
const SIG_ERR: usize = usize::MAX;
const X_OK: i32 = 1;

pub const GLYPH_OK: &str = "✓";
pub const GLYPH_FAIL: &str = "✗";

pub const DEFAULT_ROOTS: &[&str] = &[
    "packages/pulumi/library/go",
    "packages/pulumi/examples/go-foundation",
    "infrastructure/pulumi/platform/repo-config",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub red: &'static str,
    pub green: &'static str,
    pub yellow: &'static str,
    pub cyan: &'static str,
    pub reset: &'static str,
}

impl Palette {
    pub const COLOR: Self = Self {
        red: "\x1b[31m",
        green: "\x1b[32m",
        yellow: "\x1b[33m",
        cyan: "\x1b[36m",
        reset: "\x1b[0m",
    };

    pub const PLAIN: Self = Self {
        red: "",
        green: "",
        yellow: "",
        cyan: "",
        reset: "",
    };

    pub fn for_tty(is_tty: bool) -> Self {
        if is_tty {
            Self::COLOR
        } else {
            Self::PLAIN
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Fix,
    Check,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ParseOutcome {
    Help,
    UnknownFlag(String),
    /// `--jobs` / `-j` given a value that is not a positive integer.
    InvalidJobs(String),
    /// `--jobs` / `-j` given as the last argument, with no value after it.
    MissingJobsValue(String),
    Run {
        mode: Mode,
        roots: Vec<String>,
        jobs: Option<usize>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum ParseOutcomeOs {
    Help,
    UnknownFlag(Vec<u8>),
    InvalidJobs(Vec<u8>),
    MissingJobsValue(Vec<u8>),
    Run {
        mode: Mode,
        roots: Vec<Vec<u8>>,
        jobs: Option<usize>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum CollectError {
    MissingModule(String),
    MissingRoot(String),
    ZeroModules(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum CollectErrorOs {
    MissingModule(Vec<u8>),
    MissingRoot(Vec<u8>),
    ZeroModules(Vec<u8>),
}

fn write_fd_all(fd: i32, mut bytes: &[u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        let n = unsafe { write(fd, bytes.as_ptr() as *const c_void, bytes.len()) };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "failed to write whole buffer",
            ));
        }
        bytes = &bytes[n as usize..];
    }
    Ok(())
}

fn write_stderr(bytes: &[u8]) {
    let _ = write_fd_all(2, bytes);
}

fn os_error_message(err: &io::Error) -> Vec<u8> {
    if let Some(errno) = err.raw_os_error() {
        unsafe {
            let ptr = strerror(errno);
            if !ptr.is_null() {
                return CStr::from_ptr(ptr).to_bytes().to_vec();
            }
        }
    }
    let s = err.to_string();
    if let Some(idx) = s.rfind(" (os error ") {
        s[..idx].as_bytes().to_vec()
    } else {
        s.into_bytes()
    }
}

fn report_builtin_write_error(argv0: &[u8], line: usize, builtin: &[u8], err: &io::Error) {
    let mut msg = Vec::new();
    msg.extend_from_slice(argv0);
    msg.extend_from_slice(format!(": line {line}: ").as_bytes());
    msg.extend_from_slice(builtin);
    msg.extend_from_slice(b": write error: ");
    msg.extend_from_slice(&os_error_message(err));
    msg.push(b'\n');
    write_stderr(&msg);
}

fn printf_stdout(argv0: &[u8], line: usize, bytes: &[u8]) -> Result<(), i32> {
    if let Err(e) = write_fd_all(1, bytes) {
        report_builtin_write_error(argv0, line, b"printf", &e);
        return Err(1);
    }
    Ok(())
}

fn printf_stderr(argv0: &[u8], line: usize, bytes: &[u8]) -> Result<(), i32> {
    if let Err(e) = write_fd_all(2, bytes) {
        report_builtin_write_error(argv0, line, b"printf", &e);
        return Err(1);
    }
    Ok(())
}

fn exit_status_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        code
    } else if let Some(sig) = status.signal() {
        128 + sig
    } else {
        1
    }
}

/// Compare two byte strings using the active C locale (`strcoll`), falling back
/// to byte comparison (`memcmp`) on ties to match `sort(1)`'s last-resort order.
pub fn locale_cmp(a: &[u8], b: &[u8]) -> CmpOrdering {
    let mut ca = Vec::with_capacity(a.len() + 1);
    for &byte in a {
        if byte == 0 {
            break;
        }
        ca.push(byte);
    }
    ca.push(0);
    let mut cb = Vec::with_capacity(b.len() + 1);
    for &byte in b {
        if byte == 0 {
            break;
        }
        cb.push(byte);
    }
    cb.push(0);
    let res = unsafe { strcoll(ca.as_ptr() as *const c_char, cb.as_ptr() as *const c_char) };
    match res.cmp(&0) {
        CmpOrdering::Equal => a.cmp(b),
        ord => ord,
    }
}

/// Extract lines 21..=70 of `tidy.sh`, matching `sed -n '21,70p' "$0"`.
pub fn help_text() -> String {
    let mut out = String::new();
    for line in TIDY_SH_SOURCE.lines().skip(20).take(50) {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Parse a `--jobs` / `GOMOD_JOBS` value: ASCII digits only, and above zero.
/// A sign, whitespace, an empty string or an overflowing number is rejected.
pub fn parse_jobs_value(value: &[u8]) -> Option<usize> {
    if value.is_empty() || !value.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let n: usize = std::str::from_utf8(value).ok()?.parse().ok()?;
    if n == 0 {
        None
    } else {
        Some(n)
    }
}

/// Concurrency used for `--check` when neither `--jobs` nor `GOMOD_JOBS` is set:
/// the machine's parallelism, capped at 4 so a big runner does not hammer the
/// module proxy.
pub fn default_jobs() -> usize {
    thread::available_parallelism()
        .map(|n| n.get().min(4))
        .unwrap_or(4)
}

/// Resolve the effective job count. `cli` (already validated by the parser)
/// wins over `env` (the raw `GOMOD_JOBS` value). An unset or empty `GOMOD_JOBS`
/// means "use the default"; any other value must be a positive integer, and a
/// bad one comes back as `Err` carrying the offending bytes.
pub fn resolve_jobs(cli: Option<usize>, env: Option<&OsStr>) -> Result<usize, Vec<u8>> {
    if let Some(n) = cli {
        return Ok(n);
    }
    match env {
        None => Ok(default_jobs()),
        Some(v) if v.is_empty() => Ok(default_jobs()),
        Some(v) => parse_jobs_value(v.as_bytes()).ok_or_else(|| v.as_bytes().to_vec()),
    }
}

/// Parse command-line arguments (excluding argv[0]) as raw byte slices with exact `tidy.sh` semantics,
/// plus `--jobs N`, `--jobs=N`, `-j N`, `-jN` and `-j=N`. Pure: it never reads the environment.
pub fn parse_args_os<I, S>(args: I) -> ParseOutcomeOs
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut mode = Mode::Fix;
    let mut roots: Vec<Vec<u8>> = Vec::new();
    let mut jobs: Option<usize> = None;
    let args: Vec<Vec<u8>> = args
        .into_iter()
        .map(|a| a.as_ref().as_bytes().to_vec())
        .collect();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_slice();
        i += 1;
        let jobs_value: Option<&[u8]> = match arg {
            b"--jobs" | b"-j" => {
                let Some(next) = args.get(i) else {
                    return ParseOutcomeOs::MissingJobsValue(arg.to_vec());
                };
                i += 1;
                Some(next.as_slice())
            }
            s if s.starts_with(b"--jobs=") => Some(&s[b"--jobs=".len()..]),
            s if s.starts_with(b"-j=") => Some(&s[b"-j=".len()..]),
            s if s.starts_with(b"-j") => Some(&s[b"-j".len()..]),
            _ => None,
        };
        if let Some(value) = jobs_value {
            match parse_jobs_value(value) {
                Some(n) => jobs = Some(n),
                None => return ParseOutcomeOs::InvalidJobs(value.to_vec()),
            }
            continue;
        }
        match arg {
            b"--check" => mode = Mode::Check,
            b"--fix" => mode = Mode::Fix,
            b"-h" | b"--help" => return ParseOutcomeOs::Help,
            s if s.starts_with(b"-") => return ParseOutcomeOs::UnknownFlag(s.to_vec()),
            s => roots.push(s.to_vec()),
        }
    }
    if roots.is_empty() {
        roots = DEFAULT_ROOTS
            .iter()
            .map(|s| s.as_bytes().to_vec())
            .collect();
    }
    ParseOutcomeOs::Run { mode, roots, jobs }
}

/// Parse command-line arguments (excluding argv[0]) with exact `tidy.sh` semantics.
pub fn parse_args<I, S>(args: I) -> ParseOutcome
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let lossy = |b: Vec<u8>| String::from_utf8_lossy(&b).into_owned();
    match parse_args_os(args.into_iter().map(|s| OsString::from(s.as_ref()))) {
        ParseOutcomeOs::Help => ParseOutcome::Help,
        ParseOutcomeOs::UnknownFlag(b) => ParseOutcome::UnknownFlag(lossy(b)),
        ParseOutcomeOs::InvalidJobs(b) => ParseOutcome::InvalidJobs(lossy(b)),
        ParseOutcomeOs::MissingJobsValue(b) => ParseOutcome::MissingJobsValue(lossy(b)),
        ParseOutcomeOs::Run { mode, roots, jobs } => ParseOutcome::Run {
            mode,
            roots: roots.into_iter().map(lossy).collect(),
            jobs,
        },
    }
}

/// POSIX `dirname(1)` byte implementation.
pub fn posix_dirname_bytes(path: &[u8]) -> Vec<u8> {
    if path.is_empty() {
        return b".".to_vec();
    }
    if path.iter().all(|&b| b == b'/') {
        return b"/".to_vec();
    }
    let mut end = path.len();
    while end > 0 && path[end - 1] == b'/' {
        end -= 1;
    }
    let trimmed = &path[..end];
    let Some(slash_idx) = trimmed.iter().rposition(|&b| b == b'/') else {
        return b".".to_vec();
    };
    let mut parent_end = slash_idx;
    while parent_end > 0 && trimmed[parent_end - 1] == b'/' {
        parent_end -= 1;
    }
    if parent_end == 0 {
        b"/".to_vec()
    } else {
        trimmed[..parent_end].to_vec()
    }
}

/// POSIX `dirname(1)` string implementation.
pub fn posix_dirname(path: &str) -> String {
    String::from_utf8_lossy(&posix_dirname_bytes(path.as_bytes())).into_owned()
}

/// Compute logical `PWD` after `cd <target>` from `current_pwd` in raw bytes.
pub fn logical_cd_bytes(current_pwd: &[u8], target: &[u8]) -> Vec<u8> {
    let mut combined = Vec::new();
    if target.starts_with(b"/") {
        combined.extend_from_slice(target);
    } else {
        combined.extend_from_slice(current_pwd);
        if !current_pwd.ends_with(b"/") {
            combined.push(b'/');
        }
        combined.extend_from_slice(target);
    }
    let mut parts: Vec<&[u8]> = Vec::new();
    for seg in combined.split(|&b| b == b'/') {
        match seg {
            b"" | b"." => {}
            b".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    if parts.is_empty() {
        b"/".to_vec()
    } else {
        let mut out = Vec::new();
        for part in parts {
            out.push(b'/');
            out.extend_from_slice(part);
        }
        out
    }
}

/// Compute logical `PWD` after `cd <target>` from `current_pwd`.
pub fn logical_cd(current_pwd: &str, target: &str) -> String {
    String::from_utf8_lossy(&logical_cd_bytes(current_pwd.as_bytes(), target.as_bytes()))
        .into_owned()
}

/// Format captured `go mod tidy -diff` output with 5-space indentation in raw bytes,
/// matching `printf '%s\n' "$diff_out" | sed 's/^/     /'`.
pub fn indent_diff_bytes(diff_out: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(diff_out.len() + 32);
    for line in diff_out.split(|&b| b == b'\n') {
        out.extend_from_slice(b"     ");
        out.extend_from_slice(line);
        out.push(b'\n');
    }
    out
}

/// Format captured `go mod tidy -diff` output with 5-space indentation,
/// matching `printf '%s\n' "$diff_out" | sed 's/^/     /'`.
pub fn indent_diff(diff_out: &str) -> String {
    String::from_utf8_lossy(&indent_diff_bytes(diff_out.as_bytes())).into_owned()
}

/// Classify whether `diff_file` carries a transient module-proxy / network
/// failure, with the one shared classifier (//tools/ci:transient_lib) that
/// //tools/ci:go_test_with_retry also uses.
pub fn is_transient_network_error_file(diff_file: &[u8]) -> bool {
    transient_lib::is_transient_network_error_file(Path::new(OsStr::from_bytes(diff_file)))
}

fn is_file_executable(candidate: &Path) -> bool {
    let Ok(meta) = fs::metadata(candidate) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    let bytes = candidate.as_os_str().as_bytes();
    if bytes.contains(&0) {
        return false;
    }
    let mut c_path = Vec::with_capacity(bytes.len() + 1);
    c_path.extend_from_slice(bytes);
    c_path.push(0);
    unsafe { access(c_path.as_ptr() as *const c_char, X_OK) == 0 }
}

/// Check if an executable file named `prog` exists on `PATH` (`command -v <prog>`).
pub fn is_executable_on_path_bytes(prog: &[u8]) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    if path_var.is_empty() {
        return false;
    }
    for entry in path_var.as_bytes().split(|&b| b == b':') {
        let dir = if entry.is_empty() {
            Path::new(".")
        } else {
            Path::new(OsStr::from_bytes(entry))
        };
        let candidate = dir.join(OsStr::from_bytes(prog));
        if is_file_executable(&candidate) {
            return true;
        }
    }
    false
}

/// Check if an executable file named `prog` exists on `PATH` (`command -v <prog>`).
pub fn is_executable_on_path(prog: &str) -> bool {
    is_executable_on_path_bytes(prog.as_bytes())
}

fn find_first_file_on_path(prog: &[u8]) -> Option<Vec<u8>> {
    let path_var = std::env::var_os("PATH")?;
    for entry in path_var.as_bytes().split(|&b| b == b':') {
        let dir = if entry.is_empty() {
            Path::new(".")
        } else {
            Path::new(OsStr::from_bytes(entry))
        };
        let candidate = dir.join(OsStr::from_bytes(prog));
        if candidate.exists() {
            return Some(candidate.into_os_string().into_vec());
        }
    }
    None
}

fn report_exec_error(argv0: &[u8], line: usize, prog: &[u8], err: &io::Error) -> i32 {
    let mut msg = Vec::new();
    msg.extend_from_slice(argv0);
    msg.extend_from_slice(format!(": line {line}: ").as_bytes());
    match err.kind() {
        io::ErrorKind::NotFound => {
            msg.extend_from_slice(prog);
            msg.extend_from_slice(b": command not found\n");
            write_stderr(&msg);
            127
        }
        io::ErrorKind::PermissionDenied => {
            let display_prog = find_first_file_on_path(prog).unwrap_or_else(|| prog.to_vec());
            msg.extend_from_slice(&display_prog);
            msg.extend_from_slice(b": ");
            msg.extend_from_slice(&os_error_message(err));
            msg.push(b'\n');
            write_stderr(&msg);
            126
        }
        _ => {
            msg.extend_from_slice(prog);
            msg.extend_from_slice(b": ");
            msg.extend_from_slice(&os_error_message(err));
            msg.push(b'\n');
            write_stderr(&msg);
            1
        }
    }
}

/// Find `go.mod` files under `root` excluding `*/vendor/*` by running `find` and sorting
/// its output in the user's locale (`setlocale(LC_ALL, "")` + `strcoll`), matching `tidy.sh`.
pub fn find_gomod_files_bytes(root: &[u8]) -> Vec<Vec<u8>> {
    unsafe {
        setlocale(LC_ALL, b"\0".as_ptr() as *const c_char);
    }
    let out = Command::new("find")
        .arg(OsStr::from_bytes(root))
        .args(["-name", "go.mod", "-not", "-path", "*/vendor/*"])
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .output();
    let Ok(out) = out else {
        return Vec::new();
    };
    if out.stdout.is_empty() {
        return Vec::new();
    }
    let trimmed = out.stdout.strip_suffix(b"\n").unwrap_or(&out.stdout);
    let mut lines: Vec<Vec<u8>> = trimmed
        .split(|&b| b == b'\n')
        .map(|line| line.to_vec())
        .collect();
    lines.sort_by(|a, b| locale_cmp(a, b));
    lines
}

/// Recursively find `go.mod` files under `root` excluding `*/vendor/*`, sorted in locale order.
pub fn find_gomod_files(root: &str) -> Vec<String> {
    find_gomod_files_bytes(root.as_bytes())
        .into_iter()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .collect()
}

fn join_bytes_space(items: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            out.push(b' ');
        }
        out.extend_from_slice(item);
    }
    out
}

/// Collect module directories from `roots` (as raw bytes) following `tidy.sh` rules.
pub fn collect_modules_os(roots: &[Vec<u8>]) -> Result<Vec<Vec<u8>>, CollectErrorOs> {
    let mut mods = Vec::new();
    for root in roots {
        if root.ends_with(b"/go.mod") {
            if !Path::new(OsStr::from_bytes(root)).is_file() {
                return Err(CollectErrorOs::MissingModule(root.clone()));
            }
            mods.push(posix_dirname_bytes(root));
        } else {
            if !Path::new(OsStr::from_bytes(root)).is_dir() {
                return Err(CollectErrorOs::MissingRoot(root.clone()));
            }
            for mod_file in find_gomod_files_bytes(root) {
                mods.push(posix_dirname_bytes(&mod_file));
            }
        }
    }
    if mods.is_empty() {
        return Err(CollectErrorOs::ZeroModules(join_bytes_space(roots)));
    }
    Ok(mods)
}

/// Collect module directories from `roots` following `tidy.sh` rules.
pub fn collect_modules(roots: &[String]) -> Result<Vec<String>, CollectError> {
    let byte_roots: Vec<Vec<u8>> = roots.iter().map(|s| s.as_bytes().to_vec()).collect();
    match collect_modules_os(&byte_roots) {
        Ok(mods) => Ok(mods
            .into_iter()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .collect()),
        Err(CollectErrorOs::MissingModule(m)) => Err(CollectError::MissingModule(
            String::from_utf8_lossy(&m).into_owned(),
        )),
        Err(CollectErrorOs::MissingRoot(r)) => Err(CollectError::MissingRoot(
            String::from_utf8_lossy(&r).into_owned(),
        )),
        Err(CollectErrorOs::ZeroModules(z)) => Err(CollectError::ZeroModules(
            String::from_utf8_lossy(&z).into_owned(),
        )),
    }
}

fn resolve_initial_pwd() -> Vec<u8> {
    if let Some(pwd_os) = std::env::var_os("PWD") {
        let pwd_bytes = pwd_os.as_bytes();
        if pwd_bytes.starts_with(b"/") {
            if let (Ok(m_pwd), Ok(m_dot)) = (fs::metadata(&pwd_os), fs::metadata(".")) {
                if m_pwd.dev() == m_dot.dev() && m_pwd.ino() == m_dot.ino() {
                    return pwd_os.into_vec();
                }
            }
        }
    }
    let cwd = std::env::current_dir()
        .ok()
        .map(|p| p.into_os_string().into_vec())
        .unwrap_or_else(|| b"/".to_vec());
    std::env::set_var("PWD", OsStr::from_bytes(&cwd));
    cwd
}

fn resolve_root_dir(initial_pwd: &[u8]) -> Vec<u8> {
    if let Some(val) = std::env::var_os("BUILD_WORKSPACE_DIRECTORY") {
        if !val.as_bytes().is_empty() {
            return val.into_vec();
        }
    }
    if let Ok(out) = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    {
        if out.status.success() {
            let mut stdout = out.stdout;
            while stdout.last() == Some(&b'\n') {
                stdout.pop();
            }
            return stdout;
        }
    }
    initial_pwd.to_vec()
}

fn read_mod_and_sum_snapshot(argv0: &[u8], line: usize, dir: &[u8]) -> Result<Vec<u8>, i32> {
    let mut sum_path = dir.to_vec();
    sum_path.extend_from_slice(b"/go.sum");
    if !Path::new(OsStr::from_bytes(&sum_path)).is_file() {
        return Ok(Vec::new());
    }
    let mut mod_path = dir.to_vec();
    mod_path.extend_from_slice(b"/go.mod");
    let out = match Command::new("cat")
        .arg(OsStr::from_bytes(&mod_path))
        .arg(OsStr::from_bytes(&sum_path))
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .output()
    {
        Ok(o) => o,
        Err(e) => return Err(report_exec_error(argv0, line, b"cat", &e)),
    };
    if !out.status.success() {
        return Err(exit_status_code(out.status));
    }
    let mut buf = out.stdout;
    while buf.last() == Some(&b'\n') {
        buf.pop();
    }
    Ok(buf)
}

fn run_help_sed(argv0: &[u8]) -> i32 {
    let mut child = match Command::new("sed")
        .args(["-n", "21,70p"])
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return report_exec_error(argv0, 152, b"sed", &e),
    };
    if let Some(mut stdin) = child.stdin.take() {
        let prev_pipe = unsafe { signal(SIGPIPE, SIG_IGN) };
        let _ = stdin.write_all(TIDY_SH_SOURCE.as_bytes());
        drop(stdin);
        if prev_pipe != SIG_ERR {
            unsafe {
                signal(SIGPIPE, prev_pipe);
            }
        }
    }
    match child.wait() {
        Ok(status) => exit_status_code(status),
        Err(_) => 1,
    }
}

fn build_bash_subshell_command(
    argv0: &[u8],
    dir: &[u8],
    script_after_env_restore: &[u8],
) -> Command {
    let orig_bash_env = std::env::var_os("BASH_ENV");
    let orig_env = std::env::var_os("ENV");

    let mut full_script = Vec::with_capacity(script_after_env_restore.len() + 64);
    if orig_bash_env.is_some() {
        full_script.extend_from_slice(b"export BASH_ENV=\"$2\"; ");
    }
    if orig_env.is_some() {
        full_script.extend_from_slice(b"export ENV=\"$3\"; ");
    }
    full_script.extend_from_slice(script_after_env_restore);

    let mut cmd = Command::new("bash");
    cmd.env_remove("BASH_ENV")
        .env_remove("ENV")
        .arg("-c")
        .arg(OsStr::from_bytes(&full_script))
        .arg(OsStr::from_bytes(argv0))
        .arg(OsStr::from_bytes(dir))
        .arg(orig_bash_env.unwrap_or_default())
        .arg(orig_env.unwrap_or_default());
    cmd
}

fn run_go_mod_tidy_diff(argv0: &[u8], dir: &[u8]) -> (bool, Vec<u8>) {
    let mut script = Vec::with_capacity(245 + 120);
    script.resize(245, b'\n');
    script.extend_from_slice(
        b"if [ \"${BASH_VERSINFO[0]}\" -ge 4 ]; then cd \"$1\" && go mod tidy -diff 2>&1; else\ncd \"$1\" && go mod tidy -diff 2>&1; fi",
    );
    let out = build_bash_subshell_command(argv0, dir, &script)
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .output();
    match out {
        Ok(o) => {
            let mut stdout = o.stdout;
            while stdout.last() == Some(&b'\n') {
                stdout.pop();
            }
            (o.status.success(), stdout)
        }
        Err(_) => (false, Vec::new()),
    }
}

fn run_go_mod_tidy_fix(argv0: &[u8], dir: &[u8]) -> Result<(), i32> {
    let mut script = Vec::with_capacity(235 + 38 + 140);
    script.resize(235, b'\n');
    script.extend_from_slice(b"for _ in 1; do");
    script.resize(script.len() + 38, b'\n');
    script.extend_from_slice(
        b"if [ \"${BASH_VERSINFO[0]}\" -ge 4 ]; then (cd \"$1\" && go mod tidy); else\n(cd \"$1\" && go mod tidy); fi; done",
    );
    let status = build_bash_subshell_command(argv0, dir, &script)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status();
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(exit_status_code(s)),
        Err(e) => Err(report_exec_error(argv0, 274, b"bash", &e)),
    }
}

fn sleep_backoff(argv0: &[u8], seconds: u64) -> Result<(), i32> {
    match Command::new("sleep")
        .arg(seconds.to_string())
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
    {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(exit_status_code(status)),
        Err(e) => Err(report_exec_error(argv0, 253, b"sleep", &e)),
    }
}

/// Which standard stream a buffered chunk of `--check` output belongs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Stdout,
    Stderr,
}

/// One piece of buffered output: the stream, the `tidy.sh` line number its
/// `printf` came from (used only in a write-error message), and the bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub stream: Stream,
    pub line: usize,
    pub bytes: Vec<u8>,
}

/// What `go mod tidy -diff` concluded for one module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckStatus {
    Tidy,
    Drifted,
    Unreachable,
}

/// Everything one module's check produced, buffered so parallel workers never
/// write to the terminal: the outcome, its output in order, and a fatal
/// internal error code (a failed backoff `sleep`) if one stopped it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleCheck {
    pub status: CheckStatus,
    pub output: Vec<Chunk>,
    pub fatal: Option<i32>,
}

/// Runs `go mod tidy -diff` for `(argv0, dir)`: returns success and the
/// captured, trailing-newline-trimmed combined output.
pub type DiffRunner<'a> = &'a (dyn Fn(&[u8], &[u8]) -> (bool, Vec<u8>) + Sync);
/// Sleeps `(argv0, seconds)` between retries; `Err(code)` is fatal.
pub type SleepFn<'a> = &'a (dyn Fn(&[u8], u64) -> Result<(), i32> + Sync);
/// Writes one buffered chunk to its stream; `Err(code)` stops the run.
pub type EmitFn<'a> = &'a mut dyn FnMut(&Chunk) -> Result<(), i32>;

/// Check one module, retrying transient module-proxy failures up to 3 attempts
/// in total. The transient classifier reads the captured output in memory, so
/// no temp file is shared between workers.
pub fn check_one_module(
    dir: &[u8],
    palette: Palette,
    argv0: &[u8],
    runner: DiffRunner<'_>,
    sleep_fn: SleepFn<'_>,
) -> ModuleCheck {
    let mut output = Vec::new();
    let mut attempt: u64 = 1;
    loop {
        let (ok, diff_out) = runner(argv0, dir);
        if ok {
            return ModuleCheck {
                status: CheckStatus::Tidy,
                output,
                fatal: None,
            };
        }
        let transient = transient_lib::is_transient_network_error(&diff_out);
        if attempt < 3 && transient {
            let mut msg = Vec::new();
            msg.extend_from_slice(palette.yellow.as_bytes());
            msg.push(b'~');
            msg.extend_from_slice(palette.reset.as_bytes());
            msg.push(b' ');
            msg.extend_from_slice(dir);
            msg.extend_from_slice(
                format!(" \u{2014} module proxy error, retrying ({attempt}/3)\n").as_bytes(),
            );
            output.push(Chunk {
                stream: Stream::Stderr,
                line: 251,
                bytes: msg,
            });
            if let Err(code) = sleep_fn(argv0, attempt * 5) {
                return ModuleCheck {
                    status: CheckStatus::Tidy,
                    output,
                    fatal: Some(code),
                };
            }
            attempt += 1;
            continue;
        }
        let mut line = Vec::new();
        line.extend_from_slice(palette.red.as_bytes());
        line.extend_from_slice(GLYPH_FAIL.as_bytes());
        line.extend_from_slice(palette.reset.as_bytes());
        line.push(b' ');
        line.extend_from_slice(dir);
        let (status, line_no) = if transient {
            line.extend_from_slice(" \u{2014} could not reach the module proxy\n".as_bytes());
            (CheckStatus::Unreachable, 262)
        } else {
            line.push(b'\n');
            (CheckStatus::Drifted, 266)
        };
        output.push(Chunk {
            stream: Stream::Stdout,
            line: line_no,
            bytes: line,
        });
        output.push(Chunk {
            stream: Stream::Stdout,
            line: 268,
            bytes: indent_diff_bytes(&diff_out),
        });
        return ModuleCheck {
            status,
            output,
            fatal: None,
        };
    }
}

/// Run every module's check, `jobs` at a time, and return the exit code.
///
/// Workers pull module indices from a shared counter and buffer their output
/// per module; the output is then emitted through `emit` in the original
/// (sorted) module order, so the log reads the same at any `jobs`. With
/// `jobs == 1` or a single module it runs in the calling thread and emits each
/// module as soon as it finishes. The summary goes through `emit` as well.
///
/// Exit codes match the sequential tool: 0 all tidy, 1 drift or an unreachable
/// proxy, or the first fatal internal error code in module order. After a fatal
/// error, workers take no new modules, and nothing after that module is shown.
pub fn check_modules_with(
    mods: &[Vec<u8>],
    jobs: usize,
    palette: Palette,
    argv0: &[u8],
    runner: DiffRunner<'_>,
    sleep_fn: SleepFn<'_>,
    emit: EmitFn<'_>,
) -> i32 {
    let mut drifted: usize = 0;
    let mut unreachable: usize = 0;
    let mut tally = |result: &ModuleCheck, emit: &mut dyn FnMut(&Chunk) -> Result<(), i32>| {
        for chunk in &result.output {
            emit(chunk)?;
        }
        if let Some(code) = result.fatal {
            return Err(code);
        }
        match result.status {
            CheckStatus::Tidy => {}
            CheckStatus::Drifted => drifted += 1,
            CheckStatus::Unreachable => unreachable += 1,
        }
        Ok(())
    };

    if jobs <= 1 || mods.len() <= 1 {
        for dir in mods {
            let result = check_one_module(dir, palette, argv0, runner, sleep_fn);
            if let Err(code) = tally(&result, emit) {
                return code;
            }
        }
    } else {
        let next = AtomicUsize::new(0);
        let abort = AtomicBool::new(false);
        let workers = jobs.min(mods.len());
        let mut slots: Vec<Option<ModuleCheck>> = (0..mods.len()).map(|_| None).collect();
        thread::scope(|scope| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    scope.spawn(|| {
                        let mut done = Vec::new();
                        while !abort.load(Ordering::SeqCst) {
                            let idx = next.fetch_add(1, Ordering::SeqCst);
                            if idx >= mods.len() {
                                break;
                            }
                            let result =
                                check_one_module(&mods[idx], palette, argv0, runner, sleep_fn);
                            if result.fatal.is_some() {
                                abort.store(true, Ordering::SeqCst);
                            }
                            done.push((idx, result));
                        }
                        done
                    })
                })
                .collect();
            for handle in handles {
                match handle.join() {
                    Ok(done) => {
                        for (idx, result) in done {
                            slots[idx] = Some(result);
                        }
                    }
                    Err(panic) => std::panic::resume_unwind(panic),
                }
            }
        });
        // Indices are handed out in order and a worker always finishes the
        // module it took, so every slot before the first fatal one is filled.
        for slot in &slots {
            let Some(result) = slot else {
                return 1;
            };
            if let Err(code) = tally(result, emit) {
                return code;
            }
        }
    }

    let total = mods.len();
    let mut say = |stream: Stream, line: usize, bytes: Vec<u8>| {
        emit(&Chunk {
            stream,
            line,
            bytes,
        })
    };
    let summary = (|| -> Result<i32, i32> {
        if unreachable > 0 {
            say(
                Stream::Stderr,
                286,
                format!(
                    "\n{}{} gomod{} \u{2014} could not reach the Go module proxy for {} of {} module(s) after 3 attempts.\n",
                    palette.red, GLYPH_FAIL, palette.reset, unreachable, total
                )
                .into_bytes(),
            )?;
            say(
                Stream::Stderr,
                288,
                b"   This is an INFRASTRUCTURE failure, not drift: these modules may well be tidy.\n"
                    .to_vec(),
            )?;
            say(
                Stream::Stderr,
                289,
                b"   Do NOT run `bazel run //tools/gomod:tidy` on the strength of this -- re-run the job.\n\n"
                    .to_vec(),
            )?;
            return Ok(1);
        }
        if drifted > 0 {
            say(
                Stream::Stderr,
                293,
                format!(
                    "\n{}{} gomod{} \u{2014} {} of {} module(s) are out of sync with their `replace` targets (diffs above).\n",
                    palette.red, GLYPH_FAIL, palette.reset, drifted, total
                )
                .into_bytes(),
            )?;
            say(
                Stream::Stderr,
                295,
                b"   Fix with:\n\n     bazel run //tools/gomod:tidy\n\n   then commit the go.mod/go.sum changes.\n\n"
                    .to_vec(),
            )?;
            say(
                Stream::Stderr,
                296,
                b"   If this fired on a Dependabot PR, that is the known `replace`-edge blind\n"
                    .to_vec(),
            )?;
            say(
                Stream::Stderr,
                297,
                b"   spot: it bumped a library module and cannot tidy the examples that consume\n"
                    .to_vec(),
            )?;
            say(
                Stream::Stderr,
                298,
                b"   it. Running the command above on the PR branch is the whole fix.\n".to_vec(),
            )?;
            return Ok(1);
        }
        say(
            Stream::Stdout,
            301,
            format!(
                "{}{} gomod{} \u{2014} all {} module(s) tidy\n",
                palette.green, GLYPH_OK, palette.reset, total
            )
            .into_bytes(),
        )?;
        Ok(0)
    })();
    match summary {
        Ok(code) | Err(code) => code,
    }
}

/// Entrypoint accepting the full `args_os` iterator (including `argv[0]`).
pub fn run_os<I, S>(args_os: I) -> i32
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let mut iter = args_os.into_iter().map(Into::into);
    let argv0 = iter
        .next()
        .map(|s| s.into_vec())
        .unwrap_or_else(|| b"tidy".to_vec());
    let rest: Vec<OsString> = iter.collect();
    run_with_argv0(&argv0, &rest)
}

/// Entrypoint accepting CLI arguments (excluding `argv[0]`). Returns process exit code.
pub fn run<I, S>(args: I) -> i32
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let argv0 = std::env::args_os()
        .next()
        .map(|s| s.into_vec())
        .unwrap_or_else(|| b"tidy".to_vec());
    let rest: Vec<OsString> = args
        .into_iter()
        .map(|s| OsString::from(s.as_ref()))
        .collect();
    run_with_argv0(&argv0, &rest)
}

fn run_with_argv0(argv0: &[u8], args: &[OsString]) -> i32 {
    unsafe {
        setlocale(LC_ALL, b"\0".as_ptr() as *const c_char);
    }

    // Replicate non-interactive bash reading BASH_ENV once at script startup.
    if let Some(bash_env) = std::env::var_os("BASH_ENV") {
        if !bash_env.is_empty() {
            match Command::new("bash")
                .arg("-c")
                .arg(":")
                .arg(OsStr::from_bytes(argv0))
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .status()
            {
                Ok(s) if s.success() => {}
                Ok(s) => return exit_status_code(s),
                Err(_) => {}
            }
        }
    }

    let initial_pwd = resolve_initial_pwd();

    // Lines 76-77: ROOT="${BUILD_WORKSPACE_DIRECTORY:-$(git rev-parse --show-toplevel 2>/dev/null || pwd)}"
    //              cd "${ROOT}"
    let root = resolve_root_dir(&initial_pwd);
    if let Err(e) = std::env::set_current_dir(OsStr::from_bytes(&root)) {
        let mut msg = Vec::new();
        msg.extend_from_slice(argv0);
        msg.extend_from_slice(b": line 77: cd: ");
        msg.extend_from_slice(&root);
        msg.extend_from_slice(b": ");
        msg.extend_from_slice(&os_error_message(&e));
        msg.push(b'\n');
        write_stderr(&msg);
        return 1;
    }
    let root_pwd = logical_cd_bytes(&initial_pwd, &root);
    std::env::set_var("OLDPWD", OsStr::from_bytes(&initial_pwd));
    std::env::set_var("PWD", OsStr::from_bytes(&root_pwd));

    // Line 111: export GOWORK=off
    std::env::set_var("GOWORK", "off");

    let palette = Palette::for_tty(io::stdout().is_terminal());

    let (mode, roots, cli_jobs) = match parse_args_os(args) {
        ParseOutcomeOs::Help => {
            return run_help_sed(argv0);
        }
        ParseOutcomeOs::UnknownFlag(flag) => {
            let mut msg = Vec::new();
            msg.extend_from_slice(palette.red.as_bytes());
            msg.extend_from_slice(GLYPH_FAIL.as_bytes());
            msg.extend_from_slice(b" gomod");
            msg.extend_from_slice(palette.reset.as_bytes());
            msg.extend_from_slice(" — unknown flag: ".as_bytes());
            msg.extend_from_slice(&flag);
            msg.push(b'\n');
            if let Err(code) = printf_stderr(argv0, 156, &msg) {
                return code;
            }
            return 2;
        }
        ParseOutcomeOs::InvalidJobs(value) => {
            return report_jobs_error(argv0, palette, b"invalid --jobs value: ", &value);
        }
        ParseOutcomeOs::MissingJobsValue(flag) => {
            return report_jobs_error(argv0, palette, b"missing value after ", &flag);
        }
        ParseOutcomeOs::Run { mode, roots, jobs } => (mode, roots, jobs),
    };

    // CLI wins over GOMOD_JOBS. Resolved here, not in the parser, so parsing
    // stays pure. Fix mode is sequential and ignores it, but a bad value still
    // fails fast rather than lying dormant until the next --check.
    let jobs = match resolve_jobs(cli_jobs, std::env::var_os("GOMOD_JOBS").as_deref()) {
        Ok(n) => n,
        Err(value) => {
            return report_jobs_error(argv0, palette, b"invalid GOMOD_JOBS value: ", &value);
        }
    };

    if !is_executable_on_path_bytes(b"go") {
        let mut msg = Vec::new();
        msg.extend_from_slice(palette.red.as_bytes());
        msg.extend_from_slice(GLYPH_FAIL.as_bytes());
        msg.extend_from_slice(b" gomod");
        msg.extend_from_slice(palette.reset.as_bytes());
        msg.extend_from_slice(
            " — go not on PATH. Install it (see `bazel run //:doctor`).\n".as_bytes(),
        );
        let _ = printf_stderr(argv0, 167, &msg);
        return 1;
    }

    let mods = match collect_modules_os(&roots) {
        Ok(m) => m,
        Err(CollectErrorOs::MissingModule(m)) => {
            let mut msg = Vec::new();
            msg.extend_from_slice(palette.red.as_bytes());
            msg.extend_from_slice(GLYPH_FAIL.as_bytes());
            msg.extend_from_slice(b" gomod");
            msg.extend_from_slice(palette.reset.as_bytes());
            msg.extend_from_slice(" — module does not exist: ".as_bytes());
            msg.extend_from_slice(&m);
            msg.push(b'\n');
            let _ = printf_stderr(argv0, 184, &msg);
            return 1;
        }
        Err(CollectErrorOs::MissingRoot(r)) => {
            let mut msg = Vec::new();
            msg.extend_from_slice(palette.red.as_bytes());
            msg.extend_from_slice(GLYPH_FAIL.as_bytes());
            msg.extend_from_slice(b" gomod");
            msg.extend_from_slice(palette.reset.as_bytes());
            msg.extend_from_slice(" — root does not exist: ".as_bytes());
            msg.extend_from_slice(&r);
            msg.push(b'\n');
            let _ = printf_stderr(argv0, 192, &msg);
            return 1;
        }
        Err(CollectErrorOs::ZeroModules(joined)) => {
            let mut msg = Vec::new();
            msg.extend_from_slice(palette.red.as_bytes());
            msg.extend_from_slice(GLYPH_FAIL.as_bytes());
            msg.extend_from_slice(b" gomod");
            msg.extend_from_slice(palette.reset.as_bytes());
            msg.extend_from_slice(" — found no go.mod under: ".as_bytes());
            msg.extend_from_slice(&joined);
            msg.extend_from_slice(
                b"\n   Refusing to report green: this is a broken invocation, not a tidy tree.\n",
            );
            let _ = printf_stderr(argv0, 204, &msg);
            return 1;
        }
    };

    let verb = match mode {
        Mode::Check => "checking",
        Mode::Fix => "tidying",
    };
    {
        let mut header = Vec::new();
        header.extend_from_slice(palette.cyan.as_bytes());
        header.extend_from_slice("→".as_bytes());
        header.extend_from_slice(palette.reset.as_bytes());
        header.extend_from_slice(format!(" {verb} {} module(s) under ", mods.len()).as_bytes());
        header.extend_from_slice(&join_bytes_space(&roots));
        header.push(b'\n');
        if let Err(code) = printf_stdout(argv0, 209, &header) {
            return code;
        }
    }

    if mode == Mode::Check {
        // GOWORK, OLDPWD and PWD were all set above, before any worker exists;
        // the workers only read the environment, never write it.
        let runner = |argv0: &[u8], dir: &[u8]| run_go_mod_tidy_diff(argv0, dir);
        let mut emit = |chunk: &Chunk| match chunk.stream {
            Stream::Stdout => printf_stdout(argv0, chunk.line, &chunk.bytes),
            Stream::Stderr => printf_stderr(argv0, chunk.line, &chunk.bytes),
        };
        return check_modules_with(
            &mods,
            jobs,
            palette,
            argv0,
            &runner,
            &sleep_backoff,
            &mut emit,
        );
    }

    // Fix mode rewrites go.mod/go.sum, so it stays strictly sequential.
    let mut changed: usize = 0;
    for dir in &mods {
        let before = match read_mod_and_sum_snapshot(argv0, 273, dir) {
            Ok(b) => b,
            Err(code) => return code,
        };
        if let Err(code) = run_go_mod_tidy_fix(argv0, dir) {
            return code;
        }
        let after = match read_mod_and_sum_snapshot(argv0, 276, dir) {
            Ok(a) => a,
            Err(code) => return code,
        };
        if before != after {
            changed += 1;
            let mut line = Vec::new();
            line.extend_from_slice(palette.yellow.as_bytes());
            line.push(b'~');
            line.extend_from_slice(palette.reset.as_bytes());
            line.push(b' ');
            line.extend_from_slice(dir);
            line.push(b'\n');
            if let Err(code) = printf_stdout(argv0, 279, &line) {
                return code;
            }
        }
    }
    let msg = format!(
        "{}{} gomod{} \u{2014} tidied {} module(s), {} changed\n",
        palette.green,
        GLYPH_OK,
        palette.reset,
        mods.len(),
        changed
    );
    if let Err(code) = printf_stdout(argv0, 304, msg.as_bytes()) {
        return code;
    }
    0
}

/// Print a `--jobs` / `GOMOD_JOBS` usage error and return exit code 2, the
/// same code an unknown flag gets.
fn report_jobs_error(argv0: &[u8], palette: Palette, what: &[u8], value: &[u8]) -> i32 {
    let mut msg = Vec::new();
    msg.extend_from_slice(palette.red.as_bytes());
    msg.extend_from_slice(GLYPH_FAIL.as_bytes());
    msg.extend_from_slice(b" gomod");
    msg.extend_from_slice(palette.reset.as_bytes());
    msg.extend_from_slice(b": ");
    msg.extend_from_slice(what);
    msg.extend_from_slice(value);
    msg.extend_from_slice(b" (want a positive integer)\n");
    if let Err(code) = printf_stderr(argv0, 156, &msg) {
        return code;
    }
    2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_help_text_matches_lines_21_to_70() {
        let text = help_text();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 50);
        assert!(lines[0]
            .starts_with("# tidy.sh — keep the `replace`-coupled Go modules' pins in sync."));
        assert_eq!(lines[48], "set -euo pipefail");
        assert_eq!(lines[49], "");
        assert!(text.ends_with("\n\n"));
    }

    #[test]
    fn test_parse_args_defaults_and_modes() {
        assert_eq!(
            parse_args(Vec::<&str>::new()),
            ParseOutcome::Run {
                mode: Mode::Fix,
                roots: DEFAULT_ROOTS.iter().map(|s| (*s).to_string()).collect(),
                jobs: None,
            }
        );
        assert_eq!(
            parse_args(["--check"]),
            ParseOutcome::Run {
                mode: Mode::Check,
                roots: DEFAULT_ROOTS.iter().map(|s| (*s).to_string()).collect(),
                jobs: None,
            }
        );
        assert_eq!(
            parse_args(["--check", "--fix", "a", "b/go.mod"]),
            ParseOutcome::Run {
                mode: Mode::Fix,
                roots: vec!["a".to_string(), "b/go.mod".to_string()],
                jobs: None,
            }
        );
        assert_eq!(parse_args(["-h"]), ParseOutcome::Help);
        assert_eq!(
            parse_args(["--check", "--help", "--bogus"]),
            ParseOutcome::Help
        );
        assert_eq!(
            parse_args(["--bogus", "-h"]),
            ParseOutcome::UnknownFlag("--bogus".to_string())
        );
        assert_eq!(
            parse_args(["-"]),
            ParseOutcome::UnknownFlag("-".to_string())
        );
    }

    #[test]
    fn test_posix_dirname() {
        assert_eq!(posix_dirname("src/go.mod"), "src");
        assert_eq!(posix_dirname("src/m1/go.mod"), "src/m1");
        assert_eq!(posix_dirname("src//go.mod"), "src");
        assert_eq!(posix_dirname("/go.mod"), "/");
        assert_eq!(posix_dirname("go.mod"), ".");
        assert_eq!(posix_dirname(""), ".");
        assert_eq!(posix_dirname("///"), "/");
    }

    #[test]
    fn test_logical_cd() {
        assert_eq!(logical_cd("/tmp/work", "src/m1"), "/tmp/work/src/m1");
        assert_eq!(logical_cd("/tmp/work/", "./src/../a"), "/tmp/work/a");
        assert_eq!(logical_cd("/tmp/work", "/var/folders/x"), "/var/folders/x");
    }

    #[test]
    fn test_indent_diff() {
        assert_eq!(indent_diff(""), "     \n");
        assert_eq!(
            indent_diff("-a v1.0.0\n+a v1.1.0"),
            "     -a v1.0.0\n     +a v1.1.0\n"
        );
        assert_eq!(indent_diff("a\n\nb"), "     a\n     \n     b\n");
    }

    #[test]
    fn test_palette_tty_selection() {
        assert_eq!(Palette::for_tty(true), Palette::COLOR);
        assert_eq!(Palette::for_tty(false), Palette::PLAIN);
    }

    #[test]
    fn test_locale_cmp_tiebreaker() {
        assert_eq!(locale_cmp(b"abc\0x", b"abc\0y"), CmpOrdering::Less);
        assert_eq!(locale_cmp(b"abc", b"abc"), CmpOrdering::Equal);
    }
    fn run_jobs(args: &[&str]) -> ParseOutcome {
        parse_args(args.iter().copied())
    }

    fn jobs_of(outcome: ParseOutcome) -> Option<usize> {
        match outcome {
            ParseOutcome::Run { jobs, .. } => jobs,
            other => panic!("expected Run, got {other:?}"),
        }
    }

    #[test]
    fn test_parse_jobs_flag_forms() {
        assert_eq!(jobs_of(run_jobs(&["--check", "--jobs", "3"])), Some(3));
        assert_eq!(jobs_of(run_jobs(&["--jobs=5", "--check"])), Some(5));
        assert_eq!(jobs_of(run_jobs(&["-j", "2"])), Some(2));
        assert_eq!(jobs_of(run_jobs(&["-j7"])), Some(7));
        assert_eq!(jobs_of(run_jobs(&["-j=8"])), Some(8));
        assert_eq!(jobs_of(run_jobs(&["--jobs", "04"])), Some(4));
        // The last one given wins, like --check/--fix.
        assert_eq!(jobs_of(run_jobs(&["-j", "2", "--jobs=6"])), Some(6));
        // The value is consumed, never mistaken for a root.
        assert_eq!(
            run_jobs(&["--check", "-j", "2", "a"]),
            ParseOutcome::Run {
                mode: Mode::Check,
                roots: vec!["a".to_string()],
                jobs: Some(2),
            }
        );
    }

    #[test]
    fn test_parse_jobs_invalid_values() {
        for (args, bad) in [
            (&["--jobs", "0"][..], "0"),
            (&["--jobs", "-1"][..], "-1"),
            (&["--jobs", "abc"][..], "abc"),
            (&["--jobs="][..], ""),
            (&["-j0"][..], "0"),
            (&["-j=x"][..], "x"),
            (&["-j", "+3"][..], "+3"),
            (&["-j", " 3"][..], " 3"),
            (
                &["--jobs", "99999999999999999999999999"][..],
                "99999999999999999999999999",
            ),
            (&["--jobs", "--check"][..], "--check"),
        ] {
            assert_eq!(
                run_jobs(args),
                ParseOutcome::InvalidJobs(bad.to_string()),
                "{args:?}"
            );
        }
        assert_eq!(
            run_jobs(&["--check", "--jobs"]),
            ParseOutcome::MissingJobsValue("--jobs".to_string())
        );
        assert_eq!(
            run_jobs(&["-j"]),
            ParseOutcome::MissingJobsValue("-j".to_string())
        );
        // Like unknown flags, an earlier --help still wins.
        assert_eq!(run_jobs(&["--help", "--jobs", "0"]), ParseOutcome::Help);
        // Lookalikes are not jobs flags.
        assert_eq!(
            run_jobs(&["--jobsx"]),
            ParseOutcome::UnknownFlag("--jobsx".to_string())
        );
    }

    #[test]
    fn test_resolve_jobs_env_and_cli_precedence() {
        let os = |s: &str| OsString::from(s);
        let default = default_jobs();
        assert!((1..=4).contains(&default));
        assert_eq!(resolve_jobs(None, None), Ok(default));
        assert_eq!(resolve_jobs(None, Some(&os(""))), Ok(default));
        assert_eq!(resolve_jobs(None, Some(&os("3"))), Ok(3));
        assert_eq!(resolve_jobs(None, Some(&os("16"))), Ok(16));
        // CLI overrides env, even an invalid env value.
        assert_eq!(resolve_jobs(Some(2), Some(&os("9"))), Ok(2));
        assert_eq!(resolve_jobs(Some(2), Some(&os("abc"))), Ok(2));
        for bad in ["0", "-1", "abc", " ", "1.5"] {
            assert_eq!(
                resolve_jobs(None, Some(&os(bad))),
                Err(bad.as_bytes().to_vec()),
                "{bad:?}"
            );
        }
    }

    /// Run the check engine with fakes and capture everything it emits.
    fn run_check(
        mods: &[&str],
        jobs: usize,
        runner: DiffRunner<'_>,
        sleep_fn: SleepFn<'_>,
    ) -> (i32, Vec<Chunk>) {
        let mods: Vec<Vec<u8>> = mods.iter().map(|m| m.as_bytes().to_vec()).collect();
        let mut out = Vec::new();
        let mut emit = |c: &Chunk| {
            out.push(c.clone());
            Ok(())
        };
        let code = check_modules_with(
            &mods,
            jobs,
            Palette::PLAIN,
            b"tidy",
            runner,
            sleep_fn,
            &mut emit,
        );
        (code, out)
    }

    fn text(chunks: &[Chunk], stream: Stream) -> String {
        chunks
            .iter()
            .filter(|c| c.stream == stream)
            .map(|c| String::from_utf8_lossy(&c.bytes).into_owned())
            .collect()
    }

    const TRANSIENT: &[u8] = b"go: example.com/x: read tcp: connection reset by peer";

    #[test]
    fn test_check_runs_modules_concurrently() {
        use std::sync::{Arc, Barrier};
        // Each of the first 3 runner calls waits at a 3-party barrier, so they
        // pass only if 3 workers are inside the runner at once. Run
        // sequentially, the first call would wait forever; the check runs on a
        // detached thread with a bounded wait, so "not parallel" fails the
        // test instead of hanging it.
        let barrier = Arc::new(Barrier::new(3));
        let in_flight = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let calls = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = std::sync::mpsc::channel();
        {
            let (barrier, in_flight, peak, calls) = (
                barrier.clone(),
                in_flight.clone(),
                peak.clone(),
                calls.clone(),
            );
            thread::spawn(move || {
                let runner = |_: &[u8], _: &[u8]| {
                    let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
                    let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(now, Ordering::SeqCst);
                    if n <= 3 {
                        barrier.wait();
                    }
                    in_flight.fetch_sub(1, Ordering::SeqCst);
                    (true, Vec::new())
                };
                let sleep = |_: &[u8], _: u64| Ok(());
                let r = run_check(&["a", "b", "c", "d", "e", "f"], 3, &runner, &sleep);
                let _ = tx.send(r);
            });
        }
        let (code, out) = rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("check did not run 3 modules concurrently");
        assert_eq!(code, 0);
        assert_eq!(
            text(&out, Stream::Stdout),
            "\u{2713} gomod \u{2014} all 6 module(s) tidy\n"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 6);
        assert_eq!(
            peak.load(Ordering::SeqCst),
            3,
            "never more than --jobs at once"
        );
    }

    #[test]
    fn test_check_jobs_one_never_overlaps() {
        let in_flight = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let runner = |_: &[u8], _: &[u8]| {
            let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            thread::sleep(std::time::Duration::from_millis(2));
            in_flight.fetch_sub(1, Ordering::SeqCst);
            (true, Vec::new())
        };
        let sleep = |_: &[u8], _: u64| Ok(());
        let (code, _) = run_check(&["a", "b", "c", "d"], 1, &runner, &sleep);
        assert_eq!(code, 0);
        assert_eq!(peak.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn test_check_transient_retry_then_recovers() {
        let attempts = AtomicUsize::new(0);
        let sleeps = std::sync::Mutex::new(Vec::new());
        let runner = |_: &[u8], _: &[u8]| {
            if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                (false, TRANSIENT.to_vec())
            } else {
                (true, Vec::new())
            }
        };
        let sleep = |_: &[u8], secs: u64| {
            sleeps.lock().unwrap().push(secs);
            Ok(())
        };
        let (code, out) = run_check(&["m"], 4, &runner, &sleep);
        assert_eq!(code, 0);
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert_eq!(*sleeps.lock().unwrap(), vec![5]);
        assert_eq!(
            text(&out, Stream::Stderr),
            "~ m \u{2014} module proxy error, retrying (1/3)\n"
        );
        assert_eq!(
            text(&out, Stream::Stdout),
            "✓ gomod \u{2014} all 1 module(s) tidy\n"
        );
    }

    #[test]
    fn test_check_three_transient_failures_is_unreachable() {
        let attempts = AtomicUsize::new(0);
        let sleeps = std::sync::Mutex::new(Vec::new());
        let runner = |_: &[u8], _: &[u8]| {
            attempts.fetch_add(1, Ordering::SeqCst);
            (false, TRANSIENT.to_vec())
        };
        let sleep = |_: &[u8], secs: u64| {
            sleeps.lock().unwrap().push(secs);
            Ok(())
        };
        let (code, out) = run_check(&["m"], 2, &runner, &sleep);
        assert_eq!(code, 1);
        assert_eq!(attempts.load(Ordering::SeqCst), 3);
        assert_eq!(*sleeps.lock().unwrap(), vec![5, 10]);
        let stdout = text(&out, Stream::Stdout);
        assert!(stdout.starts_with("✗ m \u{2014} could not reach the module proxy\n"));
        assert!(stdout.contains("     go: example.com/x: read tcp: connection reset by peer\n"));
        let stderr = text(&out, Stream::Stderr);
        assert!(stderr.contains("retrying (1/3)"));
        assert!(stderr.contains("retrying (2/3)"));
        assert!(!stderr.contains("retrying (3/3)"));
        assert!(stderr.contains("could not reach the Go module proxy for 1 of 1 module(s)"));
    }

    #[test]
    fn test_check_fatal_sleep_error_stops_with_its_code() {
        let runner = |_: &[u8], dir: &[u8]| {
            if dir == b"b" {
                (false, TRANSIENT.to_vec())
            } else {
                (true, Vec::new())
            }
        };
        let sleep = |_: &[u8], _: u64| Err(130);
        for jobs in [1, 3] {
            let (code, out) = run_check(&["a", "b", "c"], jobs, &runner, &sleep);
            assert_eq!(code, 130, "jobs={jobs}");
            assert_eq!(
                text(&out, Stream::Stderr),
                "~ b \u{2014} module proxy error, retrying (1/3)\n"
            );
            assert_eq!(text(&out, Stream::Stdout), "", "no summary after a fatal");
        }
    }

    #[test]
    fn test_check_output_is_deterministic_in_module_order() {
        // Mixed outcomes, and later modules finish FIRST (earlier ones sleep
        // longer), so completion order is the reverse of module order.
        let mods = ["m0", "m1", "m2", "m3", "m4", "m5"];
        let transient_seen = std::sync::Mutex::new(std::collections::HashSet::new());
        let runner = |_: &[u8], dir: &[u8]| {
            let idx = (dir[1] - b'0') as u64;
            thread::sleep(std::time::Duration::from_millis((6 - idx) * 5));
            match dir {
                b"m1" | b"m4" => (false, format!("-x v1\n+x v2 {}", idx).into_bytes()),
                b"m2" => (false, TRANSIENT.to_vec()),
                b"m3" => {
                    // Transient once, then fine.
                    if transient_seen.lock().unwrap().insert(dir.to_vec()) {
                        (false, TRANSIENT.to_vec())
                    } else {
                        (true, Vec::new())
                    }
                }
                _ => (true, Vec::new()),
            }
        };
        let sleep = |_: &[u8], _: u64| Ok(());

        let (seq_code, seq_out) = run_check(&mods, 1, &runner, &sleep);
        transient_seen.lock().unwrap().clear();
        let (par_code, par_out) = run_check(&mods, 4, &runner, &sleep);

        assert_eq!(seq_code, 1);
        assert_eq!(par_code, 1);
        assert_eq!(seq_out, par_out, "parallel output must match sequential");

        let expected_stdout = "\
✗ m1
     -x v1
     +x v2 1
✗ m2 \u{2014} could not reach the module proxy
     go: example.com/x: read tcp: connection reset by peer
✗ m4
     -x v1
     +x v2 4
";
        assert_eq!(text(&par_out, Stream::Stdout), expected_stdout);
        let stderr = text(&par_out, Stream::Stderr);
        let retry_lines: Vec<&str> = stderr.lines().filter(|l| l.contains("retrying")).collect();
        assert_eq!(
            retry_lines,
            vec![
                "~ m2 \u{2014} module proxy error, retrying (1/3)",
                "~ m2 \u{2014} module proxy error, retrying (2/3)",
                "~ m3 \u{2014} module proxy error, retrying (1/3)",
            ]
        );
        // Unreachable outranks drift in the summary, as in the sequential tool.
        assert!(stderr.contains("could not reach the Go module proxy for 1 of 6 module(s)"));
        assert!(!stderr.contains("out of sync"));
    }

    #[test]
    fn test_check_drift_summary_and_line_numbers() {
        let runner = |_: &[u8], dir: &[u8]| {
            if dir == b"b" {
                (false, b"-y v1\n+y v2".to_vec())
            } else {
                (true, Vec::new())
            }
        };
        let sleep = |_: &[u8], _: u64| Ok(());
        let (code, out) = run_check(&["a", "b", "c"], 2, &runner, &sleep);
        assert_eq!(code, 1);
        assert_eq!(text(&out, Stream::Stdout), "✗ b\n     -y v1\n     +y v2\n");
        let stderr = text(&out, Stream::Stderr);
        assert!(stderr.starts_with("\n✗ gomod \u{2014} 1 of 3 module(s) are out of sync"));
        assert!(stderr.contains("bazel run //tools/gomod:tidy"));
        let lines: Vec<usize> = out.iter().map(|c| c.line).collect();
        assert_eq!(lines, vec![266, 268, 293, 295, 296, 297, 298]);
    }

    #[test]
    fn test_check_emit_error_code_is_returned() {
        let runner = |_: &[u8], _: &[u8]| (false, b"-z".to_vec());
        let sleep = |_: &[u8], _: u64| Ok(());
        let mods: Vec<Vec<u8>> = vec![b"a".to_vec(), b"b".to_vec()];
        let mut emitted = 0;
        let mut emit = |_: &Chunk| {
            emitted += 1;
            Err(1)
        };
        let code = check_modules_with(
            &mods,
            2,
            Palette::PLAIN,
            b"tidy",
            &runner,
            &sleep,
            &mut emit,
        );
        assert_eq!(code, 1);
        assert_eq!(emitted, 1, "stops at the first failed write");
    }
}
