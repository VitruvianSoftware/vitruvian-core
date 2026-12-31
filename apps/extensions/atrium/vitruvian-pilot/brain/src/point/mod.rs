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

//! Pointer lanes: Freefall's `point/`, part 1 (no server needed yet).
//!
//! The planner writes `point "Click the Search button"`; Freefall hands the
//! instruction to a fast pointing model, a dexter-server, which watches the
//! target app's frames and answers with mouse rows that become ordinary
//! lines (move, click, double, drag, scroll), each through the safety gate.
//!
//!     pointer = ""                          off (default)
//!     pointer = "dexter"                    dexter-server at FREEFALL_DEXTER_URL
//!     pointer = "dexter:ws://host:8765/ws"  dexter-server at that URL
//!
//! Ported, held to Python by `tests/pointer_parity.rs` and
//! `tests/pointer_lane_parity.rs`: the wire format (`wire`, with the msgpack
//! it rides on), mouse rows to lines (`gestures`), choosing and checking the
//! server (`pointer_url`, `check_url`, `cleartext_remote`, `guard_box`), and
//! the client that streams frames to it (`dexter`). The session sends `point`
//! lines here for a client capturing one target app.
//!
//! Settings, from the environment as Freefall reads them: `FREEFALL_POINTER`,
//! `FREEFALL_DEXTER_URL`, `FREEFALL_DEXTER_ALLOW_CLEARTEXT`,
//! `FREEFALL_POINTER_GUARD_BOX`, and the server's key in
//! `FREEFALL_DEXTER_KEY`. Freefall's config-file limits (20 s, 2 presses)
//! are fixed here.

pub mod dexter;
pub mod gestures;
pub mod msgpack;
pub mod wire;

use std::net::IpAddr;

use freefall_pycompat::text;

/// Bad pointer config, or a dexter-server this client cannot use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerError(pub String);

fn err<T>(msg: impl Into<String>) -> Result<T, PointerError> {
    Err(PointerError(msg.into()))
}

/// The parts of `urllib.parse.urlsplit` a dexter URL needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url {
    pub scheme: String,
    pub netloc: String,
    pub path: String,
    pub query: String,
    pub fragment: String,
}

impl Url {
    fn userinfo(&self) -> Option<&str> {
        self.netloc.rsplit_once('@').map(|(u, _)| u)
    }

    pub fn username(&self) -> Option<&str> {
        self.userinfo()
            .map(|u| u.split_once(':').map_or(u, |(n, _)| n))
    }

    pub fn password(&self) -> Option<&str> {
        self.userinfo()
            .and_then(|u| u.split_once(':').map(|(_, p)| p))
    }

    /// `hostname`: lowercased, brackets off, None when empty.
    pub fn hostname(&self) -> Option<String> {
        let hostinfo = self
            .netloc
            .rsplit_once('@')
            .map_or(self.netloc.as_str(), |(_, h)| h);
        let host = if let Some((_, bracketed)) = hostinfo.split_once('[') {
            bracketed.split_once(']').map_or(bracketed, |(h, _)| h)
        } else {
            hostinfo.split_once(':').map_or(hostinfo, |(h, _)| h)
        };
        if host.is_empty() {
            return None;
        }
        // The zone after % keeps its case.
        Some(match host.split_once('%') {
            Some((h, zone)) => format!("{}%{zone}", h.to_lowercase()),
            None => host.to_lowercase(),
        })
    }
}

/// Python's ValueError from `urlsplit`: a bad bracketed host, or a host
/// that NFKC turns into URL punctuation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidUrl;

/// `urlsplit(url)`, or Python's ValueError for a bad bracketed host.
pub fn urlsplit(url: &str) -> Result<Url, InvalidUrl> {
    // Leading C0 controls and spaces go (not trailing ones, as in
    // Python), tabs and newlines anywhere.
    let trimmed = url.trim_start_matches(|c: char| c <= ' ');
    let s: String = trimmed
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let mut rest = s.as_str();
    let mut scheme = String::new();
    if let Some(i) = rest.find(':')
        && i > 0
        && rest.as_bytes()[0].is_ascii_alphabetic()
        && rest[..i]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
    {
        scheme = rest[..i].to_ascii_lowercase();
        rest = &rest[i + 1..];
    }
    let mut netloc = String::new();
    if let Some(after) = rest.strip_prefix("//") {
        let end = after.find(['/', '?', '#']).unwrap_or(after.len());
        netloc = after[..end].to_string();
        rest = &after[end..];
        let (open, close) = (netloc.contains('['), netloc.contains(']'));
        if open != close {
            return Err(InvalidUrl);
        }
        if open {
            check_bracketed_netloc(&netloc)?;
        }
    }
    let (rest, fragment) = rest.split_once('#').unwrap_or((rest, ""));
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    check_netloc(&netloc)?;
    Ok(Url {
        scheme,
        netloc,
        path: path.into(),
        query: query.into(),
        fragment: fragment.into(),
    })
}

/// `_checknetloc`: a non-ASCII host whose NFKC form turns into URL
/// punctuation (a fullwidth slash, say) is refused.
fn check_netloc(netloc: &str) -> Result<(), InvalidUrl> {
    if netloc.is_ascii() {
        return Ok(());
    }
    let n: String = netloc.chars().filter(|c| !"@:#?".contains(*c)).collect();
    let normal = icu_normalizer::ComposingNormalizerBorrowed::new_nfkc().normalize(&n);
    if n == normal {
        return Ok(());
    }
    if normal.chars().any(|c| "/?#@:".contains(c)) {
        return Err(InvalidUrl);
    }
    Ok(())
}

/// `_check_bracketed_netloc`: `[...]` holds an IPv6 address (or IPvFuture),
/// nothing before it, only `:port` after it.
fn check_bracketed_netloc(netloc: &str) -> Result<(), InvalidUrl> {
    let hostport = netloc.rsplit_once('@').map_or(netloc, |(_, h)| h);
    let Some((before, bracketed)) = hostport.split_once('[') else {
        return Ok(());
    };
    if !before.is_empty() {
        return Err(InvalidUrl);
    }
    let (host, port) = bracketed.split_once(']').unwrap_or((bracketed, ""));
    if !port.is_empty() && !port.starts_with(':') {
        return Err(InvalidUrl);
    }
    if let Some(future) = host.strip_prefix('v') {
        // IPvFuture: v<hex>.<anything>
        let ok = future.split_once('.').is_some_and(|(hex, tail)| {
            !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit()) && !tail.is_empty()
        });
        return if ok { Ok(()) } else { Err(InvalidUrl) };
    }
    let addr = host.split_once('%').map_or(host, |(a, _)| a);
    match addr.parse::<IpAddr>() {
        Ok(IpAddr::V6(_)) => Ok(()),
        _ => Err(InvalidUrl),
    }
}

/// `check_url`: a dexter-server URL this client will use. Errors never echo
/// the URL: it may hold a secret.
pub fn check_url(url: &str) -> Result<&str, PointerError> {
    let Ok(parts) = urlsplit(url) else {
        return err("dexter url is not a valid URL");
    };
    let has_userinfo =
        parts.username().is_some() || parts.password().is_some() || parts.netloc.contains('@');
    let head = url.split_once("/ws").map_or(url, |(h, _)| h);
    // First, so no later error can print a URL that carries a key.
    if has_userinfo || head.contains('@') {
        return err(
            "dexter url must not carry a user or password; set FREEFALL_DEXTER_KEY instead",
        );
    }
    if !["ws", "wss"].contains(&parts.scheme.as_str()) || parts.hostname().is_none() {
        let shown = if parts.scheme.is_empty() {
            "none".to_string()
        } else {
            parts.scheme.clone()
        };
        return err(format!(
            "dexter url must be ws:// or wss://host:port/ws (got scheme {})",
            text::repr(&shown)
        ));
    }
    if parts.path != "/ws" || !parts.query.is_empty() || !parts.fragment.is_empty() {
        return err("dexter-server speaks on the /ws path only");
    }
    Ok(url)
}

/// `is_loopback`: this Mac (localhost, 127/8, ::1, ::ffff:127/8).
pub fn is_loopback(host: Option<&str>) -> bool {
    let Some(host) = host.filter(|h| !h.is_empty()) else {
        return false;
    };
    if host.to_lowercase() == "localhost" {
        return true;
    }
    let addr = host.split_once('%').map_or(host, |(a, _)| a);
    match addr.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => v4.is_loopback() && !host.contains('%'),
        Ok(IpAddr::V6(v6)) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
        Err(_) => false,
    }
}

/// `cleartext_remote`: ws:// to a host other than this Mac, so frames would
/// cross the network unencrypted.
pub fn cleartext_remote(url: &str) -> bool {
    urlsplit(url).is_ok_and(|p| p.scheme == "ws" && !is_loopback(p.hostname().as_deref()))
}

/// `split_spec`: "dexter:ws://..." -> ("dexter", "ws://...").
fn split_spec(spec: &str) -> (String, String) {
    match spec.split_once(':') {
        None => (text::lower(text::strip(spec)), String::new()),
        Some((v, rest)) => (text::lower(text::strip(v)), text::strip(rest).to_string()),
    }
}

/// `pointer_url`: the dexter-server a pointer spec names, checked.
/// `dexter_url`: FREEFALL_DEXTER_URL; `allow_cleartext`:
/// FREEFALL_DEXTER_ALLOW_CLEARTEXT.
pub fn pointer_url(
    spec: &str,
    dexter_url: &str,
    allow_cleartext: bool,
) -> Result<String, PointerError> {
    let (vendor, rest) = split_spec(spec);
    if vendor != "dexter" {
        return err(format!(
            "unknown pointer {} (use dexter or dexter:ws://host:port/ws)",
            text::repr(spec)
        ));
    }
    let url = if rest.is_empty() {
        dexter_url.to_string()
    } else {
        rest
    };
    if url.is_empty() {
        return err(
            "pointer dexter needs FREEFALL_DEXTER_URL (for example ws://127.0.0.1:8770/ws)",
        );
    }
    check_url(&url)?;
    if cleartext_remote(&url) && !allow_cleartext {
        return err(format!(
            "{url} would send app frames to another host unencrypted. Use wss:// or an SSH tunnel to a \
             127.0.0.1 port, or set FREEFALL_DEXTER_ALLOW_CLEARTEXT=1 on a network you trust"
        ));
    }
    Ok(url)
}

/// `get_pointer`'s first check: a spec that turns the pointer off.
pub fn pointer_off(spec: &str) -> bool {
    let s = text::lower(text::strip(spec));
    spec.is_empty() || s == "off" || s == "none"
}

/// Python's `int(text)`: whitespace around it, a sign, decimal digits of
/// any script, single underscores between digits. None where Python raises
/// (and past i64, where Python would not).
pub fn py_int(s: &str) -> Option<i64> {
    let t = text::strip(s);
    let (neg, digits) = match t.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
    {
        return None;
    }
    let mut n: i64 = 0;
    for c in digits.chars().filter(|c| *c != '_') {
        let d = text::digit_value(c)?;
        n = n.checked_mul(10)?.checked_add(i64::from(d))?;
    }
    Some(if neg { -n } else { n })
}

/// `guard_for`'s box: `pointer_guard_box` as x0,y0,x1,y1, None when unset.
pub fn guard_box(spec: &str) -> Result<Option<(i64, i64, i64, i64)>, PointerError> {
    if spec.is_empty() {
        return Ok(None);
    }
    let parts: Vec<Option<i64>> = spec.split(',').map(py_int).collect();
    match parts[..] {
        [Some(x0), Some(y0), Some(x1), Some(y1)] => {
            if x0.min(y0) < 0 || x1 <= x0 || y1 <= y0 {
                return err(format!(
                    "pointer_guard_box must be x0,y0,x1,y1 with 0 <= x0 < x1 and 0 <= y0 < y1 (got {})",
                    text::repr(spec)
                ));
            }
            Ok(Some((x0, y0, x1, y1)))
        }
        _ => err(format!(
            "pointer_guard_box must be x0,y0,x1,y1 (got {})",
            text::repr(spec)
        )),
    }
}

/// The pointer a session would use: its server URL and guard box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerSpec {
    pub url: String,
    pub guard: Option<(i64, i64, i64, i64)>,
}

/// `get_pointer`'s checks, in its order: off, then the URL, then the guard
/// box. None: no pointer.
pub fn get_pointer(
    spec: &str,
    dexter_url: &str,
    allow_cleartext: bool,
    guard_box_spec: &str,
) -> Result<Option<PointerSpec>, PointerError> {
    if pointer_off(spec) {
        return Ok(None);
    }
    let url = pointer_url(spec, dexter_url, allow_cleartext)?;
    let guard = guard_box(guard_box_spec)?;
    Ok(Some(PointerSpec { url, guard }))
}

/// Freefall's boolean settings (`_coerce`): 1, true, yes or on.
pub fn env_true(v: &str) -> bool {
    ["1", "true", "yes", "on"].contains(&text::lower(v).as_str())
}

/// The pointer the environment asks for (`get_pointer` with
/// `load_config`'s environment); None when off. A bad setting is an error,
/// so the brain refuses to start rather than run without it.
pub fn from_env(
    env: impl Fn(&str) -> Option<String>,
) -> Result<Option<dexter::DexterPointer>, PointerError> {
    let get = |k: &str| env(k).filter(|v| !v.is_empty());
    let spec = get("FREEFALL_POINTER").unwrap_or_default();
    let Some(chosen) = get_pointer(
        &spec,
        &get("FREEFALL_DEXTER_URL").unwrap_or_default(),
        get("FREEFALL_DEXTER_ALLOW_CLEARTEXT").is_some_and(|v| env_true(&v)),
        &get("FREEFALL_POINTER_GUARD_BOX").unwrap_or_default(),
    )?
    else {
        return Ok(None);
    };
    let mut p = dexter::DexterPointer::new(&chosen.url)?;
    p.key = get("FREEFALL_DEXTER_KEY");
    p.guard = chosen.guard.map(dexter::guard_for);
    p.package_version = dexter::PACKAGE_VERSION.into();
    Ok(Some(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn no_pointer_setting_is_off() {
        assert!(from_env(env(&[])).unwrap().is_none());
        assert!(
            from_env(env(&[("FREEFALL_POINTER", "")]))
                .unwrap()
                .is_none()
        );
        assert!(
            from_env(env(&[("FREEFALL_POINTER", "off")]))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn dexter_takes_its_url_key_and_guard_from_the_environment() {
        let p = from_env(env(&[
            ("FREEFALL_POINTER", "dexter"),
            ("FREEFALL_DEXTER_URL", "ws://127.0.0.1:8770/ws"),
            ("FREEFALL_DEXTER_KEY", "k1"),
            ("FREEFALL_POINTER_GUARD_BOX", "1,2,3,4"),
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(p.url, "ws://127.0.0.1:8770/ws");
        assert_eq!(p.key.as_deref(), Some("k1"));
        assert!(p.guard.is_some());
        assert_eq!((p.max_seconds, p.max_presses, p.max_scrolls), (20.0, 2, 10));
        // An empty key is no key (Config.api_key skips it).
        let p = from_env(env(&[
            ("FREEFALL_POINTER", "dexter:ws://localhost:1/ws"),
            ("FREEFALL_DEXTER_KEY", ""),
        ]))
        .unwrap()
        .unwrap();
        assert_eq!((p.url.as_str(), p.key), ("ws://localhost:1/ws", None));
    }

    #[test]
    fn cleartext_to_another_host_needs_a_yes_in_freefalls_words() {
        let remote = [("FREEFALL_POINTER", "dexter:ws://10.0.0.2:8770/ws")];
        assert!(from_env(env(&remote)).is_err());
        for yes in ["1", "true", "YES", "On"] {
            let mut e = remote.to_vec();
            e.push(("FREEFALL_DEXTER_ALLOW_CLEARTEXT", yes));
            assert!(from_env(env(&e)).unwrap().is_some(), "{yes}");
        }
        for no in ["0", "no", "y", ""] {
            let mut e = remote.to_vec();
            e.push(("FREEFALL_DEXTER_ALLOW_CLEARTEXT", no));
            assert!(from_env(env(&e)).is_err(), "{no}");
        }
    }

    #[test]
    fn bad_settings_are_errors() {
        assert!(from_env(env(&[("FREEFALL_POINTER", "dexter")])).is_err()); // no URL
        assert!(from_env(env(&[("FREEFALL_POINTER", "nope")])).is_err());
        assert!(
            from_env(env(&[
                ("FREEFALL_POINTER", "dexter:ws://127.0.0.1:1/ws"),
                ("FREEFALL_POINTER_GUARD_BOX", "1,2,3"),
            ]))
            .is_err()
        );
    }
}
