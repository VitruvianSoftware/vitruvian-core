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

//! What `vrelay status` says. The link state comes from `status.json`, which
//! `vrelay run` rewrites every few seconds:
//! `{"state": "connected" | "connecting" | "waiting_for_sign_in",
//!   "updated_unix": N, "last_pong_unix": N, "next_retry_unix": N,
//!   "pid": N, "rules": {"paused": B, "sha256": "...", "reload_error": "..."},
//!   "reason": "...", "refused": "...", "permissions": {...}}` (`reason` only while waiting for a
//! sign-in that failed, such as a revoked refresh token; `refused` while the
//! relay's last answer was a refusal; `reload_error` when the last reload
//! did not load; `permissions`, the macOS permission state, `null` until
//! the agent's first read lands: see [`crate::privacy::Report`]).

use std::path::Path;

use serde_json::Value;

use crate::config::STATUS_STALE_SECS;
use crate::secrets::{self, SecretError, SecretStore};
use crate::state::{load_device, parse_tokens, status_path};

/// A pong this recent, after the welcome, means the link is up.
const PONG_FRESH_SECS: u64 = 60;

#[derive(Debug, Clone, PartialEq)]
pub enum Link {
    Connected,
    /// Seconds until the next try, when known.
    Connecting(Option<u64>),
    WaitingForSignIn,
    /// No `vrelay run` process, or its status file is too old to trust.
    Stopped,
}

impl Link {
    pub fn describe(&self) -> String {
        match self {
            Link::Connected => "connected".into(),
            Link::Connecting(Some(s)) => format!("connecting (next try in {s} s)"),
            Link::Connecting(None) => "connecting".into(),
            Link::WaitingForSignIn => "waiting for sign-in".into(),
            Link::Stopped => "stopped (vrelay run is not running)".into(),
        }
    }
}

/// `status.json`, if `vrelay run` wrote it recently enough to trust.
fn fresh_status(dir: &Path, now: u64) -> Option<Value> {
    let v = std::fs::read(status_path(dir))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())?;
    let u = v.get("updated_unix").and_then(Value::as_u64)?;
    (now.saturating_sub(u) <= STATUS_STALE_SECS).then_some(v)
}

/// The running `vrelay run`'s process id, from a fresh `status.json`, and
/// only while that pid is still the process that wrote it: its start time
/// (`pid_start`) must match. A crashed agent's pid taken by another program
/// is never signalled.
pub fn agent_pid(dir: &Path, now: u64) -> Option<i32> {
    pid_in(&fresh_status(dir, now)?)
}

/// [`agent_pid`], from a `status.json` already read.
fn pid_in(status: &Value) -> Option<i32> {
    let pid = i32::try_from(status.get("pid")?.as_u64()?)
        .ok()
        .filter(|p| *p > 1 && *p as u32 != std::process::id())?;
    let written = status.get("pid_start")?.as_u64()?;
    (crate::proc::process_start(pid) == Some(written)).then_some(pid)
}

/// How many calls the running agent says are in flight right now, from a
/// fresh `status.json` (0 when there is none, it is stale, or it says
/// nothing: an older agent does not write the number).
pub fn calls_in_flight(dir: &Path, now: u64) -> u64 {
    fresh_status(dir, now)
        .and_then(|v| v.get("in_flight").and_then(Value::as_u64))
        .unwrap_or(0)
}

/// Sends `vrelay run` a `SIGHUP`: it re-reads the rules and checks that
/// the sign-in is still there. False if no agent is running.
pub fn nudge_agent(dir: &Path, now: u64) -> bool {
    match agent_pid(dir, now) {
        // SAFETY: a plain signal to a pid; no memory is touched.
        Some(pid) => unsafe { libc::kill(pid, libc::SIGHUP) == 0 },
        None => false,
    }
}

/// What the running agent says about its rules: the loaded file's SHA-256,
/// how many reloads it has handled, and why the last one failed, if it did.
pub fn loaded_rules(dir: &Path, now: u64) -> Option<(String, u64, Option<String>)> {
    let v = fresh_status(dir, now)?;
    let r = v.get("rules")?;
    Some((
        r.get("sha256")?.as_str()?.to_string(),
        r.get("reloads").and_then(Value::as_u64).unwrap_or(0),
        r.get("reload_error")
            .and_then(Value::as_str)
            .map(str::to_string),
    ))
}

/// Whether the running agent has its rules paused, as of its last reload (or
/// its last `shutdown`): `None` if no fresh status says.
pub fn loaded_paused(dir: &Path, now: u64) -> Option<bool> {
    fresh_status(dir, now)?
        .get("rules")?
        .get("paused")?
        .as_bool()
}

/// The file `vrelay resume` leaves for the running agent, beside the
/// `SIGHUP`: "this reload is the person's own `resume`". It holds the time it
/// was written, in milliseconds since the Unix epoch ([`now_millis`]).
pub const RESUME_REQUEST: &str = "resume-requested";

/// A request older than this is not a request.
const RESUME_REQUEST_MILLIS: u64 = 120_000;

/// A request stamped further ahead of the clock than this is not a request.
const RESUME_REQUEST_SKEW_MILLIS: u64 = 60_000;

/// Milliseconds since the Unix epoch, from the system clock. `vrelay resume`
/// and the agent run on one Mac and read the same clock; the sub-second
/// precision is what lets a request made just after a `shutdown` be told from
/// one made just before it.
pub fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// `vrelay resume`: asks the running agent to let go of a pause it holds in
/// memory only (a `shutdown` that could not write rules.toml). Nothing else
/// writes this file: a plain reload, an edit of the rules and a call through
/// the relay never release that pause.
pub fn request_resume(dir: &Path, now_ms: u64) -> crate::Result<()> {
    crate::state::write_private(&dir.join(RESUME_REQUEST), now_ms.to_string().as_bytes())
}

/// Tests: folders in which removing the request file fails (a read-only
/// state folder), the case that must not turn a held pause off.
#[cfg(test)]
pub(crate) static FAIL_REMOVE_IN: std::sync::Mutex<Vec<std::path::PathBuf>> =
    std::sync::Mutex::new(Vec::new());

/// Removes the request file; a file that is not there is fine. Best-effort
/// tidying: callers log a failure and never act on it, because whether a
/// request counts is decided by its time and the agent's memory
/// ([`take_resume_request`]), not by whether this worked.
pub fn clear_resume_request(dir: &Path) -> std::result::Result<(), String> {
    #[cfg(test)]
    if FAIL_REMOVE_IN.lock().unwrap().iter().any(|d| d == dir) {
        return Err("test: the folder is read-only".into());
    }
    match std::fs::remove_file(dir.join(RESUME_REQUEST)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("remove {RESUME_REQUEST}: {e}")),
    }
}

/// The agent, on a reload: the time of the `vrelay resume` request that asked
/// for it, if there is one that counts. It counts only if it was made
/// strictly after `not_before_ms` (the agent's memory of its start and of its
/// latest `shutdown`) and not more than two minutes ago. The file is then
/// removed, but only to tidy: if that fails the second value says why, and
/// a request that was not honoured stays dishonoured whether or not the file
/// is still there. The caller keeps the returned time as its new
/// `not_before_ms`, so a file that could not be removed is honoured once.
pub fn take_resume_request(
    dir: &Path,
    now_ms: u64,
    not_before_ms: u64,
) -> (Option<u64>, Option<String>) {
    let Ok(text) = std::fs::read_to_string(dir.join(RESUME_REQUEST)) else {
        return (None, None);
    };
    let tidy = clear_resume_request(dir).err();
    let at = text.trim().parse::<u64>().ok().filter(|t| {
        *t > not_before_ms
            && *t <= now_ms.saturating_add(RESUME_REQUEST_SKEW_MILLIS)
            && now_ms.saturating_sub(*t) <= RESUME_REQUEST_MILLIS
    });
    (at, tidy)
}

/// How many reloads the running agent has handled; read it before the
/// `SIGHUP`, and pass it to [`wait_for_reload`].
pub fn reloads(dir: &Path, now: u64) -> Option<u64> {
    loaded_rules(dir, now).map(|(_, n, _)| n)
}

/// After a `SIGHUP`: waits (up to `limit`) until the agent has handled a
/// reload after `before` (its count when the signal was sent), then says
/// what that reload did: `Ok(true)` once it has loaded `rules.toml` as it
/// is now, `Err` with its reason if it could not. `Ok(false)` if the agent
/// never answered. An error left by an earlier reload is not this one's.
/// The status is read at least once, however late this runs: a process
/// that stalled past `limit` still sees an answer that is already there.
pub fn wait_for_reload(
    dir: &Path,
    before: Option<u64>,
    limit: std::time::Duration,
) -> Result<bool, String> {
    let want = crate::rules::file_sha256(dir);
    let end = std::time::Instant::now() + limit;
    loop {
        if let Some((sha, n, err)) = loaded_rules(dir, crate::state::now_unix()) {
            if before.is_none_or(|b| n > b) {
                if let Some(e) = err {
                    return Err(e);
                }
                if Some(&sha) == want.as_ref() {
                    return Ok(true);
                }
            }
        }
        if std::time::Instant::now() >= end {
            return Ok(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

pub fn link_state(dir: &Path, now: u64) -> Link {
    let Some(v) = std::fs::read(status_path(dir))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
    else {
        return Link::Stopped;
    };
    let num = |k: &str| v.get(k).and_then(Value::as_u64);
    match num("updated_unix") {
        Some(u) if now.saturating_sub(u) <= STATUS_STALE_SECS => {}
        _ => return Link::Stopped,
    }
    match v.get("state").and_then(Value::as_str) {
        Some("connected") => match num("last_pong_unix") {
            Some(p) if now.saturating_sub(p) <= PONG_FRESH_SECS => Link::Connected,
            _ => Link::Connecting(None),
        },
        Some("connecting") => {
            Link::Connecting(num("next_retry_unix").map(|t| t.saturating_sub(now)))
        }
        Some("waiting_for_sign_in") => Link::WaitingForSignIn,
        _ => Link::Stopped,
    }
}

/// Why `vrelay run` is waiting for a sign-in, when it says.
pub fn waiting_reason(dir: &Path, now: u64) -> Option<String> {
    if link_state(dir, now) != Link::WaitingForSignIn {
        return None;
    }
    let v: Value = serde_json::from_slice(&std::fs::read(status_path(dir)).ok()?).ok()?;
    v.get("reason").and_then(Value::as_str).map(str::to_string)
}

/// Why the relay last refused the link, while `vrelay run` is still trying.
pub fn refusal(dir: &Path, now: u64) -> Option<String> {
    if !matches!(link_state(dir, now), Link::Connecting(_)) {
        return None;
    }
    let v = fresh_status(dir, now)?;
    v.get("refused").and_then(Value::as_str).map(str::to_string)
}

/// Asks the running `vrelay run` to read the macOS permissions again now,
/// and, if a `vrelay permissions` request is waiting, to take it: `SIGUSR1`,
/// which does only that. (`SIGHUP` also reloads the rules, which is wrong for
/// something sent every two seconds.) An agent that has not said it handles
/// `SIGUSR1` (an older vrelay, still running after an update: the signal
/// would end it) gets `SIGHUP`, which reads them too. False if no agent is
/// running.
pub fn nudge_permissions(dir: &Path, now: u64) -> bool {
    // One read of the file for both the pid and the flag: if a new agent
    // rewrote it between two reads, an old one without the handler could be
    // sent `SIGUSR1`, which ends it.
    let Some(status) = fresh_status(dir, now) else {
        return false;
    };
    nudge_from(&status, |pid, sig| {
        // SAFETY: a plain signal to a pid; no memory is touched.
        unsafe { libc::kill(pid, sig) == 0 }
    })
}

/// [`nudge_permissions`] on a `status.json` already read: the process and the
/// signal both come from `status`. `send` delivers the signal.
fn nudge_from(status: &Value, send: impl FnOnce(i32, i32) -> bool) -> bool {
    let Some(pid) = pid_in(status) else {
        return false;
    };
    let usr1 = status
        .get("sigusr1_reads_permissions")
        .and_then(Value::as_bool)
        == Some(true);
    send(pid, if usr1 { libc::SIGUSR1 } else { libc::SIGHUP })
}

/// Whether the running `vrelay run` is holding the Mac awake right now.
/// With no agent running, nothing is.
pub fn keeping_awake(dir: &Path, now: u64) -> bool {
    fresh_status(dir, now)
        .and_then(|v| v.get("keep_awake").and_then(Value::as_bool))
        .unwrap_or(false)
}

/// A permission report older than this is not shown as current: three of
/// the agent's 60-second reads. A read that hangs (an Apple Event check can
/// block) or panics every time leaves the last report in a status file that
/// stays fresh.
pub const PERMISSIONS_STALE_SECS: u64 = 180;

/// The macOS permission state the running agent last read, from a fresh
/// `status.json`. `None` when nothing is running, its status is stale, it
/// is an older vrelay that does not write one, no read has finished yet, or
/// the last one is older than [`PERMISSIONS_STALE_SECS`].
pub fn permissions(dir: &Path, now: u64) -> Option<crate::privacy::Report> {
    crate::privacy::Report::from_json(fresh_status(dir, now)?.get("permissions")?)
        .filter(|r| now.saturating_sub(r.checked_at) <= PERMISSIONS_STALE_SECS)
}

/// What `vrelay status` says about the macOS permissions.
fn permissions_text(dir: &Path, now: u64) -> String {
    const NOT_KNOWN: &str =
        "Permissions: not known (vrelay is not running, or is older than this version).\n";
    let Some(status) = fresh_status(dir, now) else {
        return NOT_KNOWN.into();
    };
    // A running vrelay that reads them writes the key from the start
    // (`null` until its first read lands); an older one never writes it.
    match status.get("permissions") {
        Some(Value::Null) => "Permissions: being checked; try again in a minute.\n".into(),
        Some(v) => match crate::privacy::Report::from_json(v) {
            Some(r) if now.saturating_sub(r.checked_at) <= PERMISSIONS_STALE_SECS => {
                crate::privacy::render(&r)
            }
            // The reads stopped landing: one hangs or panics every time.
            Some(_) => "Permissions: the last check didn't finish. vrelay keeps trying; if \
                        this stays, restart vrelay.\n"
                .into(),
            // Not a report: damaged, or written by something else.
            None => NOT_KNOWN.into(),
        },
        None => NOT_KNOWN.into(),
    }
}

/// What to tell the person while a remote `shutdown` could not write
/// rules.toml and the running vrelay keeps access off in memory only.
pub const HELD_NOTE: &str = "remote access was turned off by a remote shutdown that could not \
    write rules.toml, so it stays off only until vrelay restarts: `vrelay pause` makes it \
    permanent, `vrelay resume` turns it back on";

/// Whether the running agent holds a pause in memory only (see
/// [`HELD_NOTE`]), from a fresh `status.json`.
pub fn held(dir: &Path, now: u64) -> bool {
    fresh_status(dir, now)
        .and_then(|v| v.get("rules")?.get("held")?.as_bool())
        .unwrap_or(false)
}

/// What to say about the rules: paused or not (as loaded, or as the file
/// says when nothing is running), and whether the file changed since.
fn rules_lines(dir: &Path, now: u64) -> Vec<String> {
    let mut out = Vec::new();
    let running = fresh_status(dir, now).and_then(|v| v.get("rules").cloned());
    match running {
        Some(r) => {
            if r.get("paused").and_then(Value::as_bool) == Some(true) {
                out.push("paused: no tools are visible and every call is refused".into());
            }
            if r.get("held").and_then(Value::as_bool) == Some(true) {
                out.push(HELD_NOTE.into());
            }
            let loaded = r.get("sha256").and_then(Value::as_str);
            if let (Some(l), Some(now_sha)) = (loaded, crate::rules::file_sha256(dir)) {
                if !l.is_empty() && l != now_sha {
                    out.push(
                        "rules.toml has changed since vrelay loaded it; run `vrelay reload` \
                         to use it (until then the rules it loaded stay in use)"
                            .into(),
                    );
                }
            }
            if let Some(e) = r.get("reload_error").and_then(Value::as_str) {
                out.push(format!(
                    "the last reload failed, so the earlier rules stay in use: {e}"
                ));
            }
        }
        None => {
            if crate::rules::load_quietly(dir).is_some_and(|r| r.paused) {
                out.push("paused in rules.toml (applies when vrelay runs)".into());
            }
        }
    }
    out
}

/// Whether anyone is signed in, as far as this process can tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignIn {
    SignedIn,
    SignedOut,
    /// The store would not answer (the error says why): not the same as
    /// signed out, so it is never reported as that.
    Unknown(SecretError),
}

/// Reads the sign-in from `store`. A store that fails is [`SignIn::Unknown`];
/// a saved sign-in that does not parse is as good as none.
pub fn sign_in_state(store: &dyn SecretStore) -> SignIn {
    match store.get(secrets::TOKENS) {
        Ok(Some(bytes)) if parse_tokens(&bytes).is_ok() => SignIn::SignedIn,
        Ok(_) => SignIn::SignedOut,
        Err(e) => SignIn::Unknown(e),
    }
}

/// What `Sign-in:` says when the store would not answer.
fn unknown_sign_in(why: &SecretError) -> String {
    if why.is_session_refused() {
        "unknown (this session can't read the login Keychain)".into()
    } else {
        format!("unknown ({why})")
    }
}

pub fn render(dir: &Path, now: u64) -> String {
    render_with(dir, now, &*secrets::for_dir(dir))
}

/// [`render`] with the secret store given.
pub fn render_with(dir: &Path, now: u64, store: &dyn SecretStore) -> String {
    render_for(dir, now, &sign_in_state(store))
}

/// [`render`] with the sign-in already read.
pub fn render_for(dir: &Path, now: u64, sign_in: &SignIn) -> String {
    let mut out = String::new();
    match sign_in {
        SignIn::SignedIn => out.push_str("Sign-in:  signed in\n"),
        SignIn::SignedOut => out.push_str("Sign-in:  signed out (run `vrelay login`)\n"),
        SignIn::Unknown(why) => {
            out.push_str(&format!("Sign-in:  {}\n", unknown_sign_in(why)));
            // The running vrelay reads the same Keychain from the desktop
            // session, where it works: if its link is up, it is signed in.
            if link_state(dir, now) == Link::Connected {
                out.push_str(
                    "          the running vrelay is connected, so as far as it is \
                     concerned you are signed in\n",
                );
            }
        }
    }
    match load_device(dir) {
        Some(d) => {
            out.push_str(&format!("Device:   {}\n", d.device_id));
            out.push_str(&format!("MCP URL:  {}\n", d.mcp_url));
        }
        None => out.push_str("Device:   not registered\n"),
    }
    out.push_str(&format!("Link:     {}\n", link_state(dir, now).describe()));
    if let Some(why) = waiting_reason(dir, now) {
        out.push_str(&format!("Why:      {why}\n"));
    }
    if let Some(why) = refusal(dir, now) {
        out.push_str(&format!("Refused:  {why}\n"));
    }
    out.push_str(&format!(
        "Keeping this Mac awake: {}\n",
        if keeping_awake(dir, now) { "yes" } else { "no" }
    ));
    for l in rules_lines(dir, now) {
        out.push_str(&format!("Rules:    {l}\n"));
    }
    for w in crate::rules::file_warnings(dir) {
        out.push_str(&format!("Rules:    {w}\n"));
    }
    out.push_str(&permissions_text(dir, now));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{save_device, save_tokens, test_dir, write_private, DeviceInfo, Tokens};

    fn sign_in(dir: &Path) {
        save_tokens(
            dir,
            &Tokens {
                access_token: "a".into(),
                refresh_token: Some("r".into()),
                expires_at_unix: 9,
            },
        )
        .unwrap();
        save_device(
            dir,
            &DeviceInfo {
                device_id: "dev-1".into(),
                mcp_url: "https://relay.example/mcp/d/dev-1".into(),
                app_mcp_url: None,
            },
        )
        .unwrap();
    }

    fn write_status(dir: &Path, body: &str) {
        write_private(&status_path(dir), body.as_bytes()).unwrap();
    }

    #[test]
    fn status_says_whether_the_mac_is_kept_awake() {
        let dir = test_dir("status-awake");
        // Nothing running: nothing is holding it awake.
        assert!(render(&dir, 1000).contains("Keeping this Mac awake: no\n"));
        write_status(
            &dir,
            r#"{"state":"connected","updated_unix":999,"last_pong_unix":999,"keep_awake":true}"#,
        );
        assert!(render(&dir, 1000).contains("Keeping this Mac awake: yes\n"));
        write_status(
            &dir,
            r#"{"state":"connected","updated_unix":999,"last_pong_unix":999,"keep_awake":false}"#,
        );
        assert!(render(&dir, 1000).contains("Keeping this Mac awake: no\n"));
        // A status from an older vrelay, or a stale one: no.
        write_status(&dir, r#"{"state":"connected","updated_unix":999}"#);
        assert!(render(&dir, 1000).contains("Keeping this Mac awake: no\n"));
        write_status(
            &dir,
            r#"{"state":"connected","updated_unix":1,"keep_awake":true}"#,
        );
        assert!(render(&dir, 1000).contains("Keeping this Mac awake: no\n"));
    }

    /// An SSH session cannot read the login Keychain. Saying "signed out"
    /// then is wrong (and sends the person to sign in again for nothing).
    #[test]
    fn a_keychain_this_session_cannot_read_is_unknown_never_signed_out() {
        let dir = test_dir("status-denied");
        let out = render_with(&dir, 1000, &crate::secrets::DeniedInSession);
        assert!(
            out.contains("Sign-in:  unknown (this session can't read the login Keychain)\n"),
            "{out}"
        );
        assert!(!out.contains("signed out"), "{out}");
        assert!(!out.contains("signed in"), "{out}");
        // Nothing running: nothing to add about a running vrelay.
        assert!(!out.contains("running vrelay"), "{out}");
    }

    #[test]
    fn unknown_sign_in_adds_what_the_running_vrelay_says_when_it_is_connected() {
        let dir = test_dir("status-denied-connected");
        write_status(
            &dir,
            r#"{"state":"connected","updated_unix":999,"last_pong_unix":999}"#,
        );
        let out = render_with(&dir, 1000, &crate::secrets::DeniedInSession);
        assert!(out.contains("Link:     connected\n"), "{out}");
        assert!(
            out.contains(
                "Sign-in:  unknown (this session can't read the login Keychain)\n          \
                 the running vrelay is connected, so as far as it is concerned you are signed in\n"
            ),
            "{out}"
        );
        // Not connected (connecting, or a status too old to trust): no claim.
        for body in [
            r#"{"state":"connecting","updated_unix":999}"#,
            r#"{"state":"connected","updated_unix":1,"last_pong_unix":1}"#,
            r#"{"state":"waiting_for_sign_in","updated_unix":999}"#,
        ] {
            write_status(&dir, body);
            let out = render_with(&dir, 1000, &crate::secrets::DeniedInSession);
            assert!(!out.contains("as far as it is concerned"), "{body}: {out}");
            assert!(!out.contains("signed out"), "{body}: {out}");
        }
    }

    #[test]
    fn another_keychain_failure_is_unknown_with_its_reason() {
        struct Locked;
        impl SecretStore for Locked {
            fn get(&self, _: &str) -> Result<Option<Vec<u8>>, secrets::SecretError> {
                Err(secrets::SecretError::new(
                    "read tokens from the Keychain: locked",
                ))
            }
            fn set(&self, _: &str, _: &[u8]) -> Result<(), secrets::SecretError> {
                unreachable!()
            }
            fn delete(&self, _: &str) -> Result<(), secrets::SecretError> {
                unreachable!()
            }
        }
        let out = render_with(&test_dir("status-locked"), 1000, &Locked);
        assert!(
            out.contains("Sign-in:  unknown (read tokens from the Keychain: locked)\n"),
            "{out}"
        );
        assert!(!out.contains("signed out"), "{out}");
    }

    #[test]
    fn a_readable_store_still_says_signed_in_or_out() {
        let dir = test_dir("status-readable");
        let files = secrets::FileSecrets::new(&dir);
        assert_eq!(sign_in_state(&files), SignIn::SignedOut);
        sign_in(&dir);
        assert_eq!(sign_in_state(&files), SignIn::SignedIn);
        // A saved sign-in that does not parse is as good as none.
        files.set(secrets::TOKENS, b"not json").unwrap();
        assert_eq!(sign_in_state(&files), SignIn::SignedOut);
    }

    #[test]
    fn status_reports_signed_out() {
        let dir = test_dir("status-out");
        let out = render(&dir, 1000);
        assert!(out.contains("signed out"), "{out}");
        assert!(out.contains("stopped"), "{out}");
        assert!(!out.contains("signed in"), "{out}");
    }

    #[test]
    fn status_reports_stopped_when_status_file_is_stale() {
        let dir = test_dir("status-stale");
        sign_in(&dir);
        write_status(
            &dir,
            r#"{"state":"connected","updated_unix":880,"last_pong_unix":880}"#,
        );
        let out = render(&dir, 1000);
        assert!(out.contains("signed in"), "{out}");
        assert!(
            out.contains("dev-1") && out.contains("/mcp/d/dev-1"),
            "{out}"
        );
        assert!(out.contains("Link:     stopped"), "{out}");
    }

    #[test]
    fn status_shows_why_it_waits_for_sign_in() {
        let dir = test_dir("status-why");
        write_status(
            &dir,
            r#"{"state":"waiting_for_sign_in","updated_unix":995,"reason":"sign in again: run `vrelay login` (invalid_grant)"}"#,
        );
        let out = render(&dir, 1000);
        assert!(out.contains("Link:     waiting for sign-in"), "{out}");
        assert!(out.contains("Why:      sign in again"), "{out}");
        // Only while waiting, and only when the file says why.
        write_status(
            &dir,
            r#"{"state":"waiting_for_sign_in","updated_unix":995}"#,
        );
        assert!(!render(&dir, 1000).contains("Why:"));
        write_status(
            &dir,
            r#"{"state":"connecting","updated_unix":995,"reason":"x"}"#,
        );
        assert!(!render(&dir, 1000).contains("Why:"));
    }

    #[test]
    fn the_staleness_boundary_is_60_seconds() {
        let dir = test_dir("status-boundary");
        let body = r#"{"state":"waiting_for_sign_in","updated_unix":1000}"#;
        write_status(&dir, body);
        assert_eq!(link_state(&dir, 1059), Link::WaitingForSignIn);
        assert_eq!(link_state(&dir, 1060), Link::WaitingForSignIn);
        assert_eq!(link_state(&dir, 1061), Link::Stopped);
    }

    #[test]
    fn link_states_follow_the_status_file() {
        let dir = test_dir("status-states");
        let now = 1000;
        write_status(
            &dir,
            r#"{"state":"connected","updated_unix":995,"last_pong_unix":990}"#,
        );
        assert_eq!(link_state(&dir, now), Link::Connected);
        // Welcome received but no pong for over a minute: not connected.
        write_status(
            &dir,
            r#"{"state":"connected","updated_unix":995,"last_pong_unix":900}"#,
        );
        assert_eq!(link_state(&dir, now), Link::Connecting(None));
        write_status(
            &dir,
            r#"{"state":"connecting","updated_unix":995,"next_retry_unix":1004}"#,
        );
        assert_eq!(link_state(&dir, now), Link::Connecting(Some(4)));
        write_status(
            &dir,
            r#"{"state":"waiting_for_sign_in","updated_unix":995}"#,
        );
        assert_eq!(link_state(&dir, now), Link::WaitingForSignIn);
        write_status(&dir, "not json");
        assert_eq!(link_state(&dir, now), Link::Stopped);
    }

    #[test]
    fn status_warns_when_an_edited_rules_file_has_a_command_that_never_matches() {
        let dir = test_dir("status-rules");
        assert!(!render(&dir, 1000).contains("Rules:"));
        // The defaults hide no tool, so a hidden list is never "missing"
        // one; an entry that can never match is what a file can still get
        // wrong.
        write_private(
            &crate::rules::rules_path(&dir),
            b"hidden = []\nno_prompt = []\nno_prompt_commands = [\"git status; rm x\"]\n",
        )
        .unwrap();
        let out = render(&dir, 1000);
        assert!(out.contains("Rules:    "), "{out}");
        assert!(out.contains("git status; rm x"), "{out}");
    }
}

#[cfg(test)]
mod reload_tests {
    use super::*;
    use crate::state::{now_unix, test_dir, write_private};

    fn status(dir: &Path, reloads: u64, sha: &str, err: Option<&str>) {
        let mut rules = serde_json::json!({"paused": false, "sha256": sha, "reloads": reloads});
        if let Some(e) = err {
            rules["reload_error"] = serde_json::json!(e);
        }
        let body = serde_json::json!({
            "state": "connected", "updated_unix": now_unix(), "pid": 99999,
            "rules": rules,
        });
        write_private(&status_path(dir), body.to_string().as_bytes()).unwrap();
    }

    /// `vrelay status` tells the person when the running agent holds a pause
    /// in memory only, and how to make it permanent or turn it back on.
    #[test]
    fn status_says_when_a_pause_is_held_in_memory_only() {
        let dir = test_dir("status-held");
        std::fs::create_dir_all(&dir).unwrap();
        let write = |held: bool| {
            let mut rules = serde_json::json!({"paused": true, "sha256": "", "reloads": 1});
            if held {
                rules["held"] = serde_json::json!(true);
            }
            let body = serde_json::json!({
                "state": "connected", "updated_unix": now_unix(), "pid": 99999,
                "rules": rules,
            });
            write_private(&status_path(&dir), body.to_string().as_bytes()).unwrap();
        };
        write(false);
        assert!(!held(&dir, now_unix()));
        let out = render(&dir, now_unix());
        assert!(out.contains("Rules:    paused:"), "{out}");
        assert!(!out.contains("`vrelay resume`"), "{out}");
        write(true);
        assert!(held(&dir, now_unix()));
        let out = render(&dir, now_unix());
        assert!(out.contains(HELD_NOTE), "{out}");
        assert!(out.contains("`vrelay pause` makes it permanent"), "{out}");
        assert!(out.contains("`vrelay resume` turns it back on"), "{out}");
    }

    /// `vrelay resume`'s request to the agent: it counts only if made strictly
    /// after the agent's `not_before`, and not long ago or from the future;
    /// and whether it counts never depends on the file being removed.
    #[test]
    fn a_resume_request_counts_only_when_after_not_before_and_recent() {
        let dir = test_dir("status-resume-request");
        std::fs::create_dir_all(&dir).unwrap();
        let now = 1_000_000_000;
        // None written: nothing to take.
        assert_eq!(take_resume_request(&dir, now, 0), (None, None));
        // Made after `not_before`: counts, and the file is tidied away.
        request_resume(&dir, now - 5).unwrap();
        assert!(dir.join(RESUME_REQUEST).exists());
        assert_eq!(
            take_resume_request(&dir, now, now - 100),
            (Some(now - 5), None)
        );
        assert!(!dir.join(RESUME_REQUEST).exists());
        assert_eq!(take_resume_request(&dir, now, 0), (None, None));
        // At or before `not_before` (the same millisecond as a shutdown
        // included): never.
        for t in [now - 100, now - 101, now - 5000] {
            request_resume(&dir, t).unwrap();
            assert_eq!(take_resume_request(&dir, now, now - 100).0, None, "{t}");
        }
        // One millisecond later does.
        request_resume(&dir, now - 99).unwrap();
        assert_eq!(take_resume_request(&dir, now, now - 100).0, Some(now - 99));
        // Too old, from the far future, or not a time: no.
        for text in ["1", "999999999999999", "now", "", "12.5"] {
            std::fs::write(dir.join(RESUME_REQUEST), text).unwrap();
            assert_eq!(take_resume_request(&dir, now, 0).0, None, "{text:?}");
        }
        let old = (now - RESUME_REQUEST_MILLIS - 1).to_string();
        std::fs::write(dir.join(RESUME_REQUEST), old).unwrap();
        assert_eq!(take_resume_request(&dir, now, 0).0, None);
        // Taken back by the one who wrote it.
        request_resume(&dir, now).unwrap();
        clear_resume_request(&dir).unwrap();
        assert_eq!(take_resume_request(&dir, now, 0), (None, None));
        // A file that cannot be removed: reported, and the verdict is the
        // same. A request before `not_before` is still refused on every look.
        FAIL_REMOVE_IN.lock().unwrap().push(dir.clone());
        request_resume(&dir, now - 500).unwrap();
        for _ in 0..3 {
            let (at, tidy) = take_resume_request(&dir, now, now - 100);
            assert_eq!(at, None);
            assert!(tidy.unwrap().contains("read-only"));
            assert!(dir.join(RESUME_REQUEST).exists());
        }
        FAIL_REMOVE_IN.lock().unwrap().retain(|d| d != &dir);
    }

    /// Re-review N1: right after the SIGHUP the file still holds the last
    /// reload's error. The wait goes by the agent's reload count, so a
    /// fixed file is confirmed, not refused with the old error.
    #[test]
    fn an_old_reload_error_is_not_this_reloads_answer() {
        let dir = test_dir("status-reload-seq");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(crate::rules::rules_path(&dir), "hidden=[]\nno_prompt=[]\n").unwrap();
        let fixed = crate::rules::file_sha256(&dir).unwrap();
        status(&dir, 1, "old-digest", Some("rules.toml: the old typo"));
        let before = reloads(&dir, now_unix());
        assert_eq!(before, Some(1));
        let d = dir.clone();
        let agent = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            status(&d, 2, &fixed, None);
        });
        // Only a failing run waits this long; at 10 s, a busy Mac once ran
        // past it before the stand-in agent got to write.
        let got = wait_for_reload(&dir, before, std::time::Duration::from_secs(60));
        agent.join().unwrap();
        assert_eq!(got, Ok(true));
        // A reload that fails says so, with its own error. Its answer is on
        // disk already, so no limit is too short to read it: a thread that
        // stalls past the limit still reads the status once.
        status(&dir, 3, "x", Some("rules.toml: new error"));
        assert_eq!(
            wait_for_reload(&dir, Some(2), std::time::Duration::ZERO),
            Err("rules.toml: new error".into())
        );
        // Nothing handled yet: no answer, not the old one.
        assert_eq!(
            wait_for_reload(&dir, Some(3), std::time::Duration::from_millis(200)),
            Ok(false)
        );
    }
}

#[cfg(test)]
mod identity_tests {
    use super::*;
    use crate::state::{now_unix, test_dir, write_private};

    fn status(dir: &Path, pid: u32, start: Option<u64>) {
        let mut body =
            serde_json::json!({"state": "connected", "updated_unix": now_unix(), "pid": pid});
        if let Some(s) = start {
            body["pid_start"] = serde_json::json!(s);
        }
        write_private(&status_path(dir), body.to_string().as_bytes()).unwrap();
    }

    /// Re-review N2: the pid in status.json is signalled only while it is
    /// still the process that wrote it (same start time), so a pid handed
    /// to another program after a crash is never sent SIGHUP.
    #[test]
    fn only_the_process_that_wrote_the_status_is_signalled() {
        let dir = test_dir("status-identity");
        std::fs::create_dir_all(&dir).unwrap();
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        let start = crate::proc::process_start(pid as i32).expect("a start time");
        assert_eq!(
            crate::proc::process_start(pid as i32),
            Some(start),
            "stable"
        );
        status(&dir, pid, Some(start));
        assert_eq!(agent_pid(&dir, now_unix()), Some(pid as i32));
        // Another process now has that pid (a different start), or the
        // file does not say: never.
        status(&dir, pid, Some(start + 1));
        assert_eq!(agent_pid(&dir, now_unix()), None);
        status(&dir, pid, None);
        assert_eq!(agent_pid(&dir, now_unix()), None);
        let _ = child.kill();
        let _ = child.wait();
        status(&dir, pid, Some(start));
        assert_eq!(agent_pid(&dir, now_unix()), None, "the process is gone");
    }
}

/// Task 4: the macOS permission state the running agent wrote, and what
/// `vrelay status` (and the MCP `status` tool, which prints the same) says.
#[cfg(test)]
mod permissions_tests {
    use super::*;
    use crate::state::{test_dir, write_private};

    fn write_status(dir: &Path, body: &str) {
        write_private(&status_path(dir), body.as_bytes()).unwrap();
    }

    const PERMS: &str = r#"{"checked_at":990,"responsible":"/Apps/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay","items":{"desktop":"allowed","documents":"not_asked","downloads":"not_allowed"}}"#;

    #[test]
    fn permissions_read_when_fresh() {
        let dir = test_dir("status-perms-fresh");
        write_status(
            &dir,
            &format!(r#"{{"state":"connected","updated_unix":999,"permissions":{PERMS}}}"#),
        );
        let r = permissions(&dir, 1000).expect("a report");
        assert_eq!(r.checked_at, 990);
        assert_eq!(
            r.items,
            vec![
                (
                    crate::privacy::Service::Desktop,
                    crate::privacy::State::Allowed
                ),
                (
                    crate::privacy::Service::Documents,
                    crate::privacy::State::NotAsked
                ),
                (
                    crate::privacy::Service::Downloads,
                    crate::privacy::State::NotAllowed
                ),
            ]
        );
        let out = render(&dir, 1000);
        assert!(
            out.ends_with(
                "Permissions (checked as Vitruvian Desktop Relay):\n  \
                 Desktop folder: allowed\n  \
                 Documents folder: not asked yet\n  \
                 Downloads folder: not allowed\n"
            ),
            "{out}"
        );
        assert!(!out.contains("not known"), "{out}");
    }

    #[test]
    fn permissions_none_when_stale() {
        let dir = test_dir("status-perms-stale");
        let not_known =
            "Permissions: not known (vrelay is not running, or is older than this version).\n";
        // No status file at all.
        assert_eq!(permissions(&dir, 1000), None);
        assert!(render(&dir, 1000).ends_with(not_known));
        // Too old to trust, though it carries a report.
        write_status(
            &dir,
            &format!(r#"{{"state":"connected","updated_unix":1,"permissions":{PERMS}}}"#),
        );
        assert_eq!(permissions(&dir, 1000), None);
        assert!(render(&dir, 1000).ends_with(not_known));
        // Fresh, from an older vrelay that writes none, or a damaged one.
        write_status(&dir, r#"{"state":"connected","updated_unix":999}"#);
        assert_eq!(permissions(&dir, 1000), None);
        assert!(render(&dir, 1000).ends_with(not_known));
        write_status(
            &dir,
            r#"{"state":"connected","updated_unix":999,"permissions":{"items":{}}}"#,
        );
        assert_eq!(permissions(&dir, 1000), None);
    }

    const NOT_KNOWN: &str =
        "Permissions: not known (vrelay is not running, or is older than this version).\n";
    const BEING_CHECKED: &str = "Permissions: being checked; try again in a minute.\n";
    const DIDNT_FINISH: &str = "Permissions: the last check didn't finish. vrelay keeps \
                                trying; if this stays, restart vrelay.\n";

    fn perms_at(checked_at: u64) -> String {
        format!(
            r#"{{"state":"connected","updated_unix":1000,"permissions":{{"checked_at":{checked_at},"responsible":null,"items":{{"desktop":"allowed"}}}}}}"#
        )
    }

    /// A probe that hangs or panics every time leaves the last report in
    /// place while the status stays fresh: past three ticks it is not shown
    /// as current.
    #[test]
    fn an_old_report_is_none_even_in_a_fresh_status() {
        let dir = test_dir("status-perms-old");
        write_status(&dir, &perms_at(1000 - 179));
        assert!(permissions(&dir, 1000).is_some());
        write_status(&dir, &perms_at(1000 - 180));
        assert!(permissions(&dir, 1000).is_some());
        write_status(&dir, &perms_at(1000 - 181));
        assert_eq!(permissions(&dir, 1000), None);
        let out = render(&dir, 1000);
        assert!(out.ends_with(DIDNT_FINISH), "{out}");
        assert!(!out.contains("being checked"), "{out}");
        assert!(!out.contains("Desktop folder"), "{out}");
    }

    /// A `permissions` value that is not a report (damaged, or written by
    /// something else) is not a check in progress: the existing line.
    #[test]
    fn a_damaged_report_is_not_known() {
        let dir = test_dir("status-perms-damaged");
        for p in [
            r#"{"items":{}}"#,
            r#"{"checked_at":"x"}"#,
            r#""text""#,
            "7",
            "[]",
        ] {
            write_status(
                &dir,
                &format!(r#"{{"state":"connected","updated_unix":999,"permissions":{p}}}"#),
            );
            assert_eq!(permissions(&dir, 1000), None, "{p}");
            let out = render(&dir, 1000);
            assert!(out.ends_with(NOT_KNOWN), "{p}: {out}");
        }
    }

    /// The running agent writes `"permissions": null` until its first check
    /// lands: it is being checked, not "not running".
    #[test]
    fn a_running_agent_without_a_report_yet_is_being_checked() {
        let dir = test_dir("status-perms-pending");
        write_status(
            &dir,
            r#"{"state":"connected","updated_unix":999,"permissions":null}"#,
        );
        assert_eq!(permissions(&dir, 1000), None);
        let out = render(&dir, 1000);
        assert!(out.ends_with(BEING_CHECKED), "{out}");
        assert!(!out.contains("not running"), "{out}");
    }

    /// Nothing running, a stale status, or an older vrelay (no key at all):
    /// the existing line.
    #[test]
    fn not_running_or_older_is_still_not_known() {
        let dir = test_dir("status-perms-notknown");
        assert!(render(&dir, 1000).ends_with(NOT_KNOWN));
        write_status(&dir, r#"{"state":"connected","updated_unix":999}"#);
        assert!(render(&dir, 1000).ends_with(NOT_KNOWN));
        write_status(
            &dir,
            r#"{"state":"connected","updated_unix":1,"permissions":null}"#,
        );
        assert!(render(&dir, 1000).ends_with(NOT_KNOWN));
    }
}

/// `vrelay permissions` nudges the agent with `SIGUSR1` (read the permissions
/// again, nothing else), but only one that has said it handles it: an older
/// vrelay would be ended by the signal, and gets `SIGHUP`.
#[cfg(test)]
mod nudge_tests {
    use super::*;
    use crate::state::{now_unix, test_dir, write_private};

    /// A shell that writes the name of the signal it gets into `sig`.
    fn listener(dir: &Path) -> std::process::Child {
        let sig = dir.join("sig");
        let script = format!(
            "trap 'echo usr1 > {p}' USR1; trap 'echo hup > {p}' HUP; \
             echo ready > {r}; while :; do sleep 0.05; done",
            p = sig.display(),
            r = dir.join("ready").display()
        );
        let child = std::process::Command::new("/bin/sh")
            .args(["-c", &script])
            .spawn()
            .unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !dir.join("ready").exists() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        child
    }

    fn status(dir: &Path, pid: u32, usr1: Option<bool>) {
        let start = crate::proc::process_start(pid as i32).unwrap();
        let mut body = serde_json::json!({
            "state": "connected", "updated_unix": now_unix(), "pid": pid, "pid_start": start,
        });
        if let Some(u) = usr1 {
            body["sigusr1_reads_permissions"] = serde_json::json!(u);
        }
        write_private(&status_path(dir), body.to_string().as_bytes()).unwrap();
    }

    fn signal_seen(dir: &Path) -> String {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < end {
            if let Ok(s) = std::fs::read_to_string(dir.join("sig")) {
                if !s.is_empty() {
                    let _ = std::fs::remove_file(dir.join("sig"));
                    return s.trim().to_string();
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        "nothing".into()
    }

    #[test]
    fn permissions_nudges_use_sigusr1_only_for_an_agent_that_handles_it() {
        let dir = test_dir("status-nudge-signals");
        std::fs::create_dir_all(&dir).unwrap();
        let mut child = listener(&dir);
        let pid = child.id();
        for (says, want) in [(Some(true), "usr1"), (Some(false), "hup"), (None, "hup")] {
            status(&dir, pid, says);
            assert!(nudge_permissions(&dir, now_unix()));
            assert_eq!(signal_seen(&dir), want, "{says:?}");
        }
        // The reload nudge stays SIGHUP.
        status(&dir, pid, Some(true));
        assert!(nudge_agent(&dir, now_unix()));
        assert_eq!(signal_seen(&dir), "hup");
        let _ = child.kill();
        let _ = child.wait();
        // Nothing running: nothing sent.
        assert!(!nudge_permissions(&dir, now_unix()));
    }

    /// The pid and the signal come from the same read of `status.json`: an
    /// old agent without the flag is never sent `SIGUSR1` because a newer
    /// file (a new agent, with the flag) appeared after the file was read.
    #[test]
    fn the_signal_and_the_pid_come_from_one_snapshot() {
        let dir = test_dir("status-nudge-snapshot");
        std::fs::create_dir_all(&dir).unwrap();
        let mut old = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let mut new = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        // The file as read: an old agent, no flag.
        status(&dir, old.id(), None);
        let snapshot = fresh_status(&dir, now_unix()).unwrap();
        // ... and then a new agent rewrites it, with the flag.
        status(&dir, new.id(), Some(true));
        let sent = std::cell::RefCell::new(Vec::new());
        assert!(nudge_from(&snapshot, |pid, sig| {
            sent.borrow_mut().push((pid, sig));
            true
        }));
        assert_eq!(
            *sent.borrow(),
            vec![(old.id() as i32, libc::SIGHUP)],
            "the old agent, and not SIGUSR1"
        );
        // The file as it is now names the new agent and SIGUSR1.
        let now_on_disk = fresh_status(&dir, now_unix()).unwrap();
        let sent = std::cell::RefCell::new(Vec::new());
        assert!(nudge_from(&now_on_disk, |pid, sig| {
            sent.borrow_mut().push((pid, sig));
            true
        }));
        assert_eq!(*sent.borrow(), vec![(new.id() as i32, libc::SIGUSR1)]);
        // A snapshot naming no live agent sends nothing.
        status(&dir, old.id(), Some(true));
        let snapshot = fresh_status(&dir, now_unix()).unwrap();
        let _ = old.kill();
        let _ = old.wait();
        assert!(!nudge_from(&snapshot, |_, _| panic!("sent")));
        let _ = new.kill();
        let _ = new.wait();
    }
}
