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

//! `cache.json`: the last normalized snapshot, shared by the CLI, the MCP
//! server, the dashboard, the sidecar and the Atrium extension so they do not
//! each poll PagerDuty. Reads and refreshes hold an exclusive file lock;
//! writes are atomic (temp + rename).

use crate::config::Paths;
use crate::util;
use serde_json::{json, Value};
use std::fs::{File, OpenOptions};

pub const TTL_SECS: u64 = 25;

struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn lock(paths: &Paths) -> Result<Lock, String> {
    paths.ensure().map_err(|e| e.to_string())?;
    let mut opts = OpenOptions::new();
    opts.create(true).truncate(false).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let f = opts
        .open(paths.cache_lock())
        .map_err(|e| format!("cannot open the cache lock: {e}"))?;
    f.lock()
        .map_err(|e| format!("cannot lock the cache: {e}"))?;
    Ok(Lock(f))
}

fn read_raw(paths: &Paths) -> Option<Value> {
    let text = std::fs::read_to_string(paths.cache_file()).ok()?;
    serde_json::from_str(&text).ok()
}

fn age_of(v: &Value) -> u64 {
    let at = v.get("cached_at").and_then(Value::as_u64).unwrap_or(0);
    util::now_secs().saturating_sub(at)
}

/// The cached snapshot if younger than `ttl` seconds.
pub fn read_fresh(paths: &Paths, ttl: u64) -> Option<Value> {
    let _l = lock(paths).ok()?;
    let v = read_raw(paths)?;
    if age_of(&v) <= ttl {
        v.get("snapshot").cloned()
    } else {
        None
    }
}

fn write_locked(paths: &Paths, snapshot: &Value) -> Result<(), String> {
    let doc = json!({"cached_at": util::now_secs(), "snapshot": snapshot});
    util::write_private(&paths.cache_file(), doc.to_string().as_bytes())
        .map_err(|e| format!("cannot write the cache: {e}"))
}

pub fn write(paths: &Paths, snapshot: &Value) -> Result<(), String> {
    let _l = lock(paths)?;
    write_locked(paths, snapshot)
}

/// Drop the cache (after any write to PagerDuty).
pub fn invalidate(paths: &Paths) {
    if let Ok(_l) = lock(paths) {
        let _ = std::fs::remove_file(paths.cache_file());
    }
}

/// The cached snapshot when fresh (unless `force`), else `refresh()`'s,
/// stored. The lock is held across the refresh so concurrent callers wait
/// for one fetch instead of each making their own. When the refresh fails
/// and an older snapshot exists, that one is returned with `stale: true`.
pub fn get_or_refresh(
    paths: &Paths,
    ttl: u64,
    force: bool,
    refresh: impl FnOnce() -> Result<Value, String>,
) -> Result<Value, String> {
    let _l = lock(paths)?;
    let cached = read_raw(paths);
    if !force {
        if let Some(c) = &cached {
            if age_of(c) <= ttl {
                if let Some(s) = c.get("snapshot") {
                    return Ok(s.clone());
                }
            }
        }
    }
    match refresh() {
        Ok(snap) => {
            // A failed write still returns live data.
            let _ = write_locked(paths, &snap);
            Ok(snap)
        }
        Err(e) => match cached.and_then(|c| c.get("snapshot").cloned()) {
            Some(mut old) => {
                if let Some(o) = old.as_object_mut() {
                    o.insert("stale".into(), Value::Bool(true));
                    let mut errs = o
                        .get("errors")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    errs.push(Value::String(e));
                    o.insert("errors".into(), Value::Array(errs));
                }
                Ok(old)
            }
            None => Err(e),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::testutil::temp_dir;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn caches_within_ttl_and_refreshes_when_forced() {
        let dir = temp_dir("cache");
        let paths = Paths::at(dir.join("home"));
        let calls = AtomicUsize::new(0);
        let fetch = || {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(json!({"incidents": [], "stale": false}))
        };
        get_or_refresh(&paths, TTL_SECS, false, fetch).unwrap();
        get_or_refresh(&paths, TTL_SECS, false, || Ok(json!({"x": 1}))).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let forced = get_or_refresh(&paths, TTL_SECS, true, || Ok(json!({"x": 2}))).unwrap();
        assert_eq!(forced["x"], 2);
        assert_eq!(read_fresh(&paths, TTL_SECS).unwrap()["x"], 2);
        invalidate(&paths);
        assert!(read_fresh(&paths, TTL_SECS).is_none());
    }

    #[test]
    fn serves_stale_on_failure() {
        let dir = temp_dir("cache-stale");
        let paths = Paths::at(dir.join("home"));
        write(&paths, &json!({"incidents": [1], "stale": false})).unwrap();
        let v = get_or_refresh(&paths, TTL_SECS, true, || Err("offline".into())).unwrap();
        assert_eq!(v["stale"], true);
        assert_eq!(v["errors"][0], "offline");
        invalidate(&paths);
        assert!(get_or_refresh(&paths, TTL_SECS, true, || Err("offline".into())).is_err());
    }

    #[test]
    fn concurrent_callers_fetch_once() {
        let dir = temp_dir("cache-conc");
        let paths = Arc::new(Paths::at(dir.join("home")));
        let calls = Arc::new(AtomicUsize::new(0));
        let handles: Vec<_> = (0..6)
            .map(|_| {
                let p = paths.clone();
                let c = calls.clone();
                std::thread::spawn(move || {
                    get_or_refresh(&p, TTL_SECS, false, || {
                        c.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        Ok(json!({"ok": true}))
                    })
                    .unwrap();
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
