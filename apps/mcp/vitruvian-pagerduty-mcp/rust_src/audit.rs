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
// SPDX-License-Identifier: MIT

//! The append-only JSONL audit log (`audit.log`, 0600). Every write to
//! PagerDuty and every local runbook write records an `intent` entry first;
//! if that entry cannot be written, the write is refused (fail-closed).

use crate::config::Paths;
use crate::util;
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};

fn open(paths: &Paths) -> Result<std::fs::File, String> {
    paths
        .ensure()
        .map_err(|e| format!("cannot create {}: {e}", paths.home.display()))?;
    let path = paths.audit_file();
    let mut opts = OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let f = opts
        .open(&path)
        .map_err(|e| format!("cannot open the audit log {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // A log created by an older build or by hand is made private too.
        let _ = f.set_permissions(std::fs::Permissions::from_mode(0o600));
    }
    Ok(f)
}

/// Can the audit log be opened for appending (doctor's check)?
pub fn writable(paths: &Paths) -> bool {
    open(paths).is_ok()
}

/// Append one entry. Errors mean the entry is not on disk.
pub fn append(paths: &Paths, entry: &Value) -> Result<(), String> {
    let path = paths.audit_file();
    let mut f = open(paths)?;
    let mut line = serde_json::to_string(&util::redact(entry)).map_err(|e| e.to_string())?;
    line.push('\n');
    f.write_all(line.as_bytes())
        .and_then(|_| f.sync_data())
        .map_err(|e| format!("cannot write the audit log {}: {e}", path.display()))
}

/// A write about to happen. Returns its id (for the matching outcome).
pub struct Intent {
    pub id: String,
}

/// Record intent before a write. `Err` means: do not perform the write.
pub fn intent(
    paths: &Paths,
    source: &str,
    operation: &str,
    incident_id: Option<&str>,
    args: &Value,
) -> Result<Intent, String> {
    let id = util::random_token(9);
    let entry = json!({
        "ts": util::now_rfc3339(),
        "id": id,
        "phase": "intent",
        "source": source,
        "operation": operation,
        "incident_id": incident_id,
        "args": args,
    });
    append(paths, &entry).map_err(|e| {
        format!("refusing to {operation}: the audit log could not be written ({e})")
    })?;
    Ok(Intent { id })
}

/// Record the outcome of a write (best effort: the intent is already on
/// disk; an error is returned so callers can surface it).
pub fn outcome(
    paths: &Paths,
    intent: &Intent,
    source: &str,
    operation: &str,
    incident_id: Option<&str>,
    ok: bool,
    detail: &str,
) -> Result<(), String> {
    let detail: String = detail.chars().take(500).collect();
    append(
        paths,
        &json!({
            "ts": util::now_rfc3339(),
            "id": intent.id,
            "phase": "outcome",
            "source": source,
            "operation": operation,
            "incident_id": incident_id,
            "ok": ok,
            "detail": detail,
        }),
    )
}

/// The last `limit` entries, oldest first.
pub fn tail(paths: &Paths, limit: usize) -> Vec<Value> {
    let Ok(f) = std::fs::File::open(paths.audit_file()) else {
        return Vec::new();
    };
    let mut all: Vec<Value> = BufReader::new(f)
        .lines()
        .map_while(Result::ok)
        .filter_map(|l| serde_json::from_str(&l).ok())
        .collect();
    let start = all.len().saturating_sub(limit);
    all.drain(..start);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::testutil::temp_dir;

    #[test]
    fn appends_redacted_entries_and_tails() {
        let dir = temp_dir("audit");
        let paths = Paths::at(dir.join("home"));
        let i = intent(
            &paths,
            "cli",
            "ack",
            Some("P1"),
            &json!({"api_token": "s3cret", "note": "hi"}),
        )
        .unwrap();
        outcome(&paths, &i, "cli", "ack", Some("P1"), true, "done").unwrap();
        let text = std::fs::read_to_string(paths.audit_file()).unwrap();
        assert!(!text.contains("s3cret"));
        let entries = tail(&paths, 10);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["phase"], "intent");
        assert_eq!(entries[1]["ok"], true);
        assert_eq!(tail(&paths, 1).len(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = std::fs::metadata(paths.audit_file())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(m, 0o600);
        }
    }

    #[test]
    fn fails_closed_when_the_log_cannot_be_written() {
        let dir = temp_dir("audit-closed");
        let paths = Paths::at(dir.join("home"));
        paths.ensure().unwrap();
        // A directory where the log file should be makes every append fail.
        std::fs::create_dir_all(paths.audit_file()).unwrap();
        let err = intent(&paths, "cli", "resolve", Some("P1"), &json!({}))
            .err()
            .unwrap();
        assert!(err.contains("refusing to resolve"));
    }
}
