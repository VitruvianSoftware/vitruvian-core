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

//! remote_fallback_report — say so on the run when remote execution failed
//! and Bazel quietly ran actions on the runner instead.
//!
//! WHY. `tools/remote.bazelrc` sets `common:remote --remote_local_fallback`, so
//! when BuildBuddy refuses or cannot be reached, the action runs on the runner
//! and the lane stays green. Bazel prints NOTHING when it does that: no warning,
//! no error; the end-of-build summary only says "6 local" where it would have
//! said "6 remote". A healthy lane can show "local" too (actions tagged
//! `local`/`no-sandbox` run there on purpose, and the queue runner has no Linux
//! sandbox, so `no-remote-exec` actions show as "processwrapper-sandbox"), so
//! that summary cannot tell a fallback from a normal run. Left alone, a long
//! outage would only show up as slow green lanes.
//!
//! WHAT IT READS. `.github/actions/setup-bazel` turns on
//! `common:remote --remote_grpc_log=$RUNNER_TEMP/bazel-remote-grpc.log`. That
//! file is a sequence of `RemoteExecutionLog.LogEntry` protobufs, each preceded
//! by its length as a varint. Each entry records one gRPC call and its status.
//! Only two fields are read (checked against Bazel 9.3.2's output, see
//! testdata/):
//!
//! ```text
//! LogEntry   field 2: google.rpc.Status { 1: code (varint), 2: message }
//!            field 3: method_name (string)
//! ```
//!
//! A call counts as FAILED unless its code is OK (0), CANCELLED (1: Bazel
//! cancels its own calls, for example after a fallback wins the race) or
//! NOT_FOUND (5: an ordinary cache miss). Every other code is the server
//! refusing or failing, which is what makes Bazel fall back. Retries are logged
//! one call each, so the count is calls, not actions.
//!
//! It always exits 0: this is an alarm, not a gate. The lane's own result
//! stands either way.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;

/// The file setup-bazel points `--remote_grpc_log` at, under `$RUNNER_TEMP`.
pub const LOG_NAME: &str = "bazel-remote-grpc.log";

/// One kind of failed call: a method and the status code it got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub method: String,
    pub code: u64,
    pub count: u64,
    /// The server's message on the first such call, trimmed.
    pub message: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Every call in the log.
    pub calls: u64,
    /// Failed calls, most frequent first.
    pub failures: Vec<Failure>,
    /// The last entry was cut short (Bazel was killed while writing it).
    pub truncated: bool,
}

impl Report {
    pub fn failed_calls(&self) -> u64 {
        self.failures.iter().map(|f| f.count).sum()
    }
}

/// The gRPC status code names (google.rpc.Code).
pub fn code_name(code: u64) -> &'static str {
    match code {
        0 => "OK",
        1 => "CANCELLED",
        2 => "UNKNOWN",
        3 => "INVALID_ARGUMENT",
        4 => "DEADLINE_EXCEEDED",
        5 => "NOT_FOUND",
        6 => "ALREADY_EXISTS",
        7 => "PERMISSION_DENIED",
        8 => "RESOURCE_EXHAUSTED",
        9 => "FAILED_PRECONDITION",
        10 => "ABORTED",
        11 => "OUT_OF_RANGE",
        12 => "UNIMPLEMENTED",
        13 => "INTERNAL",
        14 => "UNAVAILABLE",
        15 => "DATA_LOSS",
        16 => "UNAUTHENTICATED",
        _ => "UNRECOGNIZED",
    }
}

/// Codes that are not a remote failure: success, Bazel cancelling its own
/// call, and a cache miss.
pub fn is_failure(code: u64) -> bool {
    !matches!(code, 0 | 1 | 5)
}

fn varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let mut v: u64 = 0;
    let mut shift = 0;
    loop {
        let byte = *b.get(*i)?;
        *i += 1;
        if shift >= 64 {
            return None;
        }
        v |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(v);
        }
        shift += 7;
    }
}

/// Walk one message's fields, calling `f(field, value)` for varints (as
/// `Ok(n)`) and length-delimited fields (as `Err(bytes)`). Fixed-width fields
/// are skipped.
fn each_field<'a>(
    msg: &'a [u8],
    mut f: impl FnMut(u64, Result<u64, &'a [u8]>),
) -> Result<(), String> {
    let mut i = 0;
    while i < msg.len() {
        let key = varint(msg, &mut i).ok_or("bad field key")?;
        let (field, wire) = (key >> 3, key & 7);
        match wire {
            0 => f(field, Ok(varint(msg, &mut i).ok_or("bad varint")?)),
            1 => i += 8,
            2 => {
                let n = varint(msg, &mut i).ok_or("bad length")? as usize;
                let end = i
                    .checked_add(n)
                    .filter(|&e| e <= msg.len())
                    .ok_or("field past end")?;
                f(field, Err(&msg[i..end]));
                i = end;
            }
            5 => i += 4,
            w => return Err(format!("unsupported wire type {w}")),
        }
    }
    if i > msg.len() {
        return Err("fixed-width field past end".into());
    }
    Ok(())
}

fn short(method: &str) -> String {
    // "build.bazel.remote.execution.v2.Execution/Execute" -> "Execution/Execute"
    match method.rsplit_once('/') {
        Some((svc, m)) => format!("{}/{m}", svc.rsplit('.').next().unwrap_or(svc)),
        None => method.to_string(),
    }
}

/// Parse a gRPC log. A cut-off last entry is reported, not an error.
pub fn parse(data: &[u8]) -> Result<Report, String> {
    let mut report = Report::default();
    let mut groups: BTreeMap<(String, u64), (u64, String)> = BTreeMap::new();
    let mut i = 0;
    while i < data.len() {
        let start = i;
        let size = match varint(data, &mut i) {
            Some(n) => n as usize,
            None => {
                report.truncated = true;
                break;
            }
        };
        let Some(end) = i.checked_add(size).filter(|&e| e <= data.len()) else {
            report.truncated = true;
            break;
        };
        let entry = &data[i..end];
        i = end;
        let mut code = 0u64;
        let mut message = String::new();
        let mut method = String::new();
        each_field(entry, |field, v| match (field, v) {
            (2, Err(status)) => {
                let _ = each_field(status, |sf, sv| match (sf, sv) {
                    (1, Ok(c)) => code = c,
                    (2, Err(m)) => message = String::from_utf8_lossy(m).into_owned(),
                    _ => {}
                });
            }
            (3, Err(m)) => method = String::from_utf8_lossy(m).into_owned(),
            _ => {}
        })
        .map_err(|e| format!("entry at byte {start}: {e}"))?;
        report.calls += 1;
        if is_failure(code) {
            let slot = groups
                .entry((short(&method), code))
                .or_insert((0, String::new()));
            slot.0 += 1;
            if slot.1.is_empty() {
                slot.1 = message.trim().chars().take(200).collect();
            }
        }
    }
    let mut failures: Vec<Failure> = groups
        .into_iter()
        .map(|((method, code), (count, message))| Failure {
            method,
            code,
            count,
            message,
        })
        .collect();
    failures.sort_by(|a, b| b.count.cmp(&a.count).then(a.method.cmp(&b.method)));
    report.failures = failures;
    Ok(report)
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (k, c) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn describe(f: &Failure) -> String {
    let mut s = format!(
        "{}x {} on {}",
        thousands(f.count),
        code_name(f.code),
        f.method
    );
    if !f.message.is_empty() {
        s.push_str(&format!(" (\"{}\")", f.message));
    }
    s
}

/// The warning's title and text, or None when nothing failed.
pub fn warning(r: &Report) -> Option<(String, String)> {
    if r.failures.is_empty() {
        return None;
    }
    let top: Vec<String> = r.failures.iter().take(3).map(describe).collect();
    let more = r.failures.len().saturating_sub(3);
    let mut text = format!(
        "Remote execution failed for some actions, so Bazel ran them on this runner instead \
         (--remote_local_fallback). The build's result stands, but this lane ran slower. \
         {} of {} remote calls failed: {}",
        thousands(r.failed_calls()),
        thousands(r.calls),
        top.join("; ")
    );
    if more > 0 {
        text.push_str(&format!("; and {more} more kinds"));
    }
    text.push_str(
        ". If this shows up on several runs, BuildBuddy remote execution is down or refusing \
         this repo's key.",
    );
    Some((
        "Remote execution failed; actions ran on the runner".to_string(),
        text,
    ))
}

/// Escape for a workflow command's message.
pub fn escape_data(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// Escape for a workflow command's property (title).
pub fn escape_property(s: &str) -> String {
    escape_data(s).replace(':', "%3A").replace(',', "%2C")
}

/// The job summary section: a table of the failures.
pub fn summary_markdown(r: &Report) -> String {
    let mut s = String::from("### Remote execution fell back to this runner\n\n");
    s.push_str(&format!(
        "{} of {} remote calls failed, so Bazel ran the affected actions here \
         (`--remote_local_fallback`). The result stands; the lane was slower.\n\n",
        thousands(r.failed_calls()),
        thousands(r.calls)
    ));
    s.push_str("| Calls | Status | Method | Server's message |\n|---:|---|---|---|\n");
    for f in &r.failures {
        let msg = f.message.replace('|', "\\|");
        s.push_str(&format!(
            "| {} | {} | `{}` | {} |\n",
            thousands(f.count),
            code_name(f.code),
            f.method,
            msg
        ));
    }
    if r.truncated {
        s.push_str("\nThe log's last entry was cut short; the counts above are up to it.\n");
    }
    s
}

impl Report {
    /// Add another log's counts to this one (a job can run several builds).
    pub fn merge(&mut self, other: Report) {
        self.calls += other.calls;
        self.truncated |= other.truncated;
        for f in other.failures {
            match self
                .failures
                .iter_mut()
                .find(|g| g.method == f.method && g.code == f.code)
            {
                Some(g) => {
                    g.count += f.count;
                    if g.message.is_empty() {
                        g.message = f.message;
                    }
                }
                None => self.failures.push(f),
            }
        }
        self.failures
            .sort_by(|a, b| b.count.cmp(&a.count).then(a.method.cmp(&b.method)));
    }
}

fn unreadable(what: &str) {
    println!(
        "::warning title={}::{}",
        escape_property("Remote fallback report could not read the gRPC log"),
        escape_data(what)
    );
}

/// `remote_fallback_report <grpc-log>...`: print the counts, and on any
/// failed call a warning annotation plus a job-summary table. Missing files
/// are skipped (no --config=remote build wrote them). Always 0. `args` are
/// the arguments after the program name.
pub fn run(args: &[Vec<u8>]) -> i32 {
    if args.is_empty() {
        eprintln!("usage: remote_fallback_report <--remote_grpc_log file>...");
        return 2;
    }
    let mut report = Report::default();
    let mut bytes = 0u64;
    let mut read_any = false;
    for path in args {
        let path = String::from_utf8_lossy(path).into_owned();
        let data = match fs::read(&path) {
            Ok(d) => d,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                unreadable(&format!("{path}: {e}"));
                continue;
            }
        };
        match parse(&data) {
            Ok(r) => {
                read_any = true;
                bytes += data.len() as u64;
                report.merge(r);
            }
            Err(e) => unreadable(&format!("{path} ({} bytes): {e}", data.len())),
        }
    }
    if !read_any {
        println!(
            "remote-fallback-report: no gRPC log to read: no --config=remote build ran here, nothing to report."
        );
        return 0;
    }
    println!(
        "remote-fallback-report: {} remote calls, {} failed ({} bytes of log{}).",
        thousands(report.calls),
        thousands(report.failed_calls()),
        thousands(bytes),
        if report.truncated {
            ", last entry cut short"
        } else {
            ""
        }
    );
    if let Some((title, text)) = warning(&report) {
        for f in &report.failures {
            println!("  {}", describe(f));
        }
        println!(
            "::warning title={}::{}",
            escape_property(&title),
            escape_data(&text)
        );
        if let Ok(summary) = std::env::var("GITHUB_STEP_SUMMARY") {
            if !summary.is_empty() {
                if let Ok(mut f) = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&summary)
                {
                    let _ = f.write_all(summary_markdown(&report).as_bytes());
                }
            }
        }
    }
    0
}
