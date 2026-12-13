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

//! //tools/ci:go_test_with_retry: `go test ./...` over every IaC Go module that
//! actually carries tests, retrying a module ONLY on a recognizable transient
//! module-proxy/network signature.
//!
//! With no arguments it searches the IaC set (`infrastructure/pulumi` and
//! `apps/*/*/infra`; the go-test-infra job). `--root <dir>` (repeatable)
//! searches only the given trees instead: example-build passes
//! `--root packages/pulumi/examples`, whose tests had never run anywhere
//! (#4205). A named root that is missing, or holds no module with tests, is an
//! error: asking for a tree and testing nothing must not read as green.
//!
//! Modules run in parallel: `--jobs <n>` (or `-j <n>`, `--jobs=<n>`, or the
//! `GO_TEST_JOBS` environment variable; the flag wins) sets how many at once,
//! defaulting to the CPU count capped at 2. Each module's output is buffered
//! and printed in sorted module order once all have finished, so the log
//! reads the same as a sequential run. While they run, a one-line progress
//! note per finished module goes to stderr. Each parallel `go test` gets
//! `-p` and `GOMAXPROCS` set to its share of the CPUs, so the workers do not
//! each start one linker per CPU and run the runner out of memory. `--jobs 1` keeps the old streaming,
//! one-module-at-a-time behaviour. Once a module fails, no new module starts,
//! and the exit status is the first failing module's in sorted order.

use shell_compat::{cat, err, out, status_code, subst};
use std::io::Read;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// True when `dir`, or any directory below it, holds a `*_test.go` entry:
/// what `find <dir> -name '*_test.go' -print -quit` answered, without a
/// subprocess per module. Like `find`, symlinks are not followed (a symlink
/// named `*_test.go` still counts, as `-name` matches it).
fn has_test_files(dir: &[u8]) -> bool {
    let entries = match std::fs::read_dir(shell_compat::path(dir)) {
        Ok(e) => e,
        Err(_) => return false,
    };
    let mut subdirs: Vec<Vec<u8>> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_bytes = std::os::unix::ffi::OsStrExt::as_bytes(name.as_os_str());
        if name_bytes.ends_with(b"_test.go") {
            return true;
        }
        if let Ok(ft) = entry.file_type() {
            if ft.is_dir() {
                subdirs.push(cat(&[dir, b"/", name_bytes]));
            }
        }
    }
    subdirs.iter().any(|d| has_test_files(d))
}

/// The names of the non-dot subdirectories of `dir` (a shell `dir/*/` glob:
/// dot-directories are skipped, as the glob skips them).
fn subdir_names(dir: &[u8]) -> Vec<Vec<u8>> {
    let mut found = Vec::new();
    if let Ok(entries) = std::fs::read_dir(shell_compat::path(dir)) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_bytes = std::os::unix::ffi::OsStrExt::as_bytes(name.as_os_str());
            if name_bytes.first() == Some(&b'.') {
                continue;
            }
            if shell_compat::is_dir(&cat(&[dir, b"/", name_bytes])) {
                found.push(name_bytes.to_vec());
            }
        }
    }
    found
}

/// The IaC roots go-test-infra tests (this tool with no arguments), relative
/// to `base`: `infrastructure/pulumi` and every `apps/*/*/infra` (the app
/// layout, `apps/<category>/<app>/infra`). The old `*/infra` glob predates
/// that layout and matched nothing once apps moved (#4178), so it is gone.
///
/// Public so //tools/ci:go_test_lanes judges coverage by the same roots this
/// tool searches, not a second hand-kept list.
pub fn iac_roots_in(base: &[u8]) -> Vec<Vec<u8>> {
    let under = |rel: &[u8]| -> Vec<u8> {
        if base == b"." {
            rel.to_vec()
        } else {
            cat(&[base, b"/", rel])
        }
    };
    let mut roots: Vec<Vec<u8>> = vec![b"infrastructure/pulumi".to_vec()];
    for category in subdir_names(&under(b"apps")) {
        let category_rel = cat(&[b"apps/", &category]);
        for app in subdir_names(&under(&category_rel)) {
            let infra = cat(&[&category_rel, b"/", &app, b"/infra"]);
            if shell_compat::is_dir(&under(&infra)) {
                roots.push(infra);
            }
        }
    }
    roots
}

fn iac_search_paths() -> Vec<Vec<u8>> {
    iac_roots_in(b".")
}

/// Every go.mod under `search_paths`, sorted, skipping vendored copies (and
/// node_modules, which an npm workspace such as ts-foundation may carry).
fn find_go_mods(search_paths: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let mut cmd = Command::new("find");
    for p in search_paths {
        cmd.arg(shell_compat::os(p));
    }
    cmd.arg("-name")
        .arg("go.mod")
        .arg("-not")
        .arg("-path")
        .arg("*/vendor/*")
        .arg("-not")
        .arg("-path")
        .arg("*/node_modules/*");
    cmd.stderr(std::process::Stdio::null());

    let r = shell_compat::capture(0, &mut cmd);
    let raw = subst(r.stdout);
    if raw.is_empty() {
        return Vec::new();
    }
    let mut mods: Vec<Vec<u8>> = shell_compat::lines(&raw);
    mods.sort();
    mods
}

/// Runs `go test ./...` in `dir` (stderr folded into stdout), retrying only a
/// transient network failure. `on_out` receives go's output as it arrives;
/// `on_err` receives this tool's own warnings and errors. With `go_procs`
/// set, go runs as `go test -p <n>` with `GOMAXPROCS=<n>`, bounding how many
/// packages (and so linkers) it builds and tests at once; None leaves go's
/// own defaults.
fn go_test_with_retry(
    dir: &[u8],
    go_procs: Option<usize>,
    on_out: &mut dyn FnMut(&[u8]),
    on_err: &mut dyn FnMut(&[u8]),
) -> i32 {
    let dir_str = String::from_utf8_lossy(dir);
    let mut last_status: i32 = 0;

    for attempt in 1..=3 {
        let p_flag = match go_procs {
            Some(p) => format!("-p {p} "),
            None => String::new(),
        };
        let shell_cmd = format!(
            "cd '{}' && go test {}./... 2>&1",
            dir_str.replace('\'', "'\\''"),
            p_flag
        );
        let mut cmd = Command::new("bash");
        cmd.arg("-c")
            .arg(&shell_cmd)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        if let Some(p) = go_procs {
            cmd.env("GOMAXPROCS", p.to_string());
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                on_err(&cat(&[
                    b"go-test-with-retry: could not start bash: ",
                    e.to_string().as_bytes(),
                    b"\n",
                ]));
                return 1;
            }
        };

        let mut captured = Vec::new();
        if let Some(mut stdout) = child.stdout.take() {
            let mut buf = [0u8; 8192];
            loop {
                match stdout.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        on_out(&buf[..n]);
                        captured.extend_from_slice(&buf[..n]);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        }

        let status = match child.wait() {
            Ok(st) => status_code(st),
            Err(_) => 1,
        };

        if status == 0 {
            return 0;
        }
        last_status = status;

        if attempt < 3 && transient_lib::is_transient_network_error(&captured) {
            let delay = attempt * 10;
            on_err(&cat(&[
                b"::warning::go test in ",
                dir,
                b" hit a transient network error (attempt ",
                attempt.to_string().as_bytes(),
                b"/3) -- retrying in ",
                delay.to_string().as_bytes(),
                b"s\n",
            ]));
            // `sleep N`, the command, as the script ran it (a test stubs it).
            let slept = Command::new("sleep").arg(delay.to_string()).status();
            if slept.is_err() {
                std::thread::sleep(std::time::Duration::from_secs(delay as u64));
            }
            continue;
        }
        return last_status;
    }
    last_status
}

/// One module's buffered run, printed after every worker has finished.
struct ModuleResult {
    rc: i32,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// A positive job count, or None for `0`, a negative or a non-number.
fn parse_jobs(v: &[u8]) -> Option<usize> {
    std::str::from_utf8(v)
        .ok()?
        .parse::<usize>()
        .ok()
        .filter(|n| *n > 0)
}

/// The CPU count capped at 2. Every module's `go test` links one test binary
/// per package, and each link can take a few GB: on a 4-vCPU/16-GB runner,
/// 4 workers each linking 4 at once (16 linkers) ran out of memory.
fn default_jobs() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().min(2))
        .unwrap_or(2)
}

/// Runs every module in `test_mods` across up to `jobs` threads. Returns one
/// slot per module, in the same order; a slot is None when the module never
/// started because an earlier-finishing one failed. Each go gets an even
/// share of the CPUs (`-p` and `GOMAXPROCS`), and each finished module prints
/// one progress line to stderr straight away.
fn run_parallel(test_mods: &[Vec<u8>], jobs: usize) -> Vec<Option<ModuleResult>> {
    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let completed = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<ModuleResult>>> =
        test_mods.iter().map(|_| Mutex::new(None)).collect();
    let workers = jobs.min(test_mods.len());
    let cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2);
    let go_procs = (cpus / workers).max(1);
    let total = test_mods.len();

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= test_mods.len() {
                    break;
                }
                let mut stdout = Vec::new();
                let mut stderr = Vec::new();
                let started = Instant::now();
                let rc = go_test_with_retry(
                    &test_mods[i],
                    Some(go_procs),
                    &mut |b: &[u8]| stdout.extend_from_slice(b),
                    &mut |b: &[u8]| stderr.extend_from_slice(b),
                );
                if rc != 0 {
                    stop.store(true, Ordering::SeqCst);
                }
                let secs = started.elapsed().as_secs_f64();
                let done = completed.fetch_add(1, Ordering::SeqCst) + 1;
                let dir = String::from_utf8_lossy(&test_mods[i]);
                let outcome = if rc == 0 {
                    "ok".to_string()
                } else {
                    format!("exit {rc}")
                };
                err(
                    format!("[go_test_with_retry] {done}/{total} {dir} ({outcome}, {secs:.1}s)\n")
                        .as_bytes(),
                );
                *slots[i].lock().unwrap_or_else(|p| p.into_inner()) =
                    Some(ModuleResult { rc, stdout, stderr });
            });
        }
    });

    slots
        .into_iter()
        .map(|m| m.into_inner().unwrap_or_else(|p| p.into_inner()))
        .collect()
}

const USAGE: &[u8] = b"usage: go_test_with_retry [--jobs <n>] [--root <dir>]...\n";

pub fn run(args: &[Vec<u8>]) -> i32 {
    let rc = shell_compat::enter_bazel_run_cwd("go_test_with_retry");
    if rc != 0 {
        return rc;
    }

    let mut roots: Vec<Vec<u8>> = Vec::new();
    let mut cli_jobs: Option<usize> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_slice() {
            b"--root" if i + 1 < args.len() => {
                roots.push(args[i + 1].clone());
                i += 2;
            }
            b"--jobs" | b"-j" => match args.get(i + 1).and_then(|v| parse_jobs(v)) {
                Some(n) => {
                    cli_jobs = Some(n);
                    i += 2;
                }
                None => {
                    err(USAGE);
                    return 2;
                }
            },
            a if a.starts_with(b"--jobs=") => match parse_jobs(&a[b"--jobs=".len()..]) {
                Some(n) => {
                    cli_jobs = Some(n);
                    i += 1;
                }
                None => {
                    err(USAGE);
                    return 2;
                }
            },
            b"-h" | b"--help" => {
                out(USAGE);
                return 0;
            }
            _ => {
                err(USAGE);
                return 2;
            }
        }
    }
    for r in &roots {
        if !shell_compat::is_dir(r) {
            err(&cat(&[
                b"::error::go_test_with_retry: --root ",
                r,
                b" is not a directory\n",
            ]));
            return 1;
        }
    }
    let jobs = match cli_jobs {
        Some(n) => n,
        None => match std::env::var_os("GO_TEST_JOBS") {
            Some(v) if !v.is_empty() => {
                match parse_jobs(std::os::unix::ffi::OsStrExt::as_bytes(v.as_os_str())) {
                    Some(n) => n,
                    None => {
                        err(USAGE);
                        return 2;
                    }
                }
            }
            _ => default_jobs(),
        },
    };
    let explicit = !roots.is_empty();
    let search_paths = if explicit { roots } else { iac_search_paths() };
    let mods = find_go_mods(&search_paths);
    let test_mods: Vec<Vec<u8>> = mods
        .iter()
        .map(|m| shell_compat::dirname(m))
        .filter(|d| has_test_files(d))
        .collect();

    if explicit && test_mods.is_empty() {
        err(b"::error::go_test_with_retry: no Go module with tests under the given --root -- refusing to report green on an empty run\n");
        return 1;
    }

    if jobs == 1 || test_mods.len() <= 1 {
        // Sequential: stream each module's output as it runs.
        for dir in &test_mods {
            out(&cat(&[b"::group::go test ", dir, b"\n"]));
            let rc = go_test_with_retry(dir, None, &mut |b: &[u8]| out(b), &mut |b: &[u8]| err(b));
            out(b"::endgroup::\n");
            if rc != 0 {
                return rc;
            }
        }
    } else {
        let results = run_parallel(&test_mods, jobs);
        let mut first_failure: i32 = 0;
        for (dir, result) in test_mods.iter().zip(&results) {
            let Some(r) = result else { continue };
            out(&cat(&[b"::group::go test ", dir, b"\n"]));
            out(&r.stdout);
            out(b"::endgroup::\n");
            err(&r.stderr);
            if r.rc != 0 && first_failure == 0 {
                first_failure = r.rc;
            }
        }
        if first_failure != 0 {
            return first_failure;
        }
    }

    out(&cat(&[
        b"ran go test in ",
        test_mods.len().to_string().as_bytes(),
        if explicit {
            b" module(s)\n" as &[u8]
        } else {
            b" IaC module(s)\n"
        },
    ]));
    0
}
