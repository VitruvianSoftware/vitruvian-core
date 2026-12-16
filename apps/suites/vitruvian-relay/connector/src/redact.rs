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

//! Takes secrets out of text before it leaves this Mac.
//!
//! Used on everything vrelay's own diagnostics tools ([`crate::diagnostics`])
//! send to the relay. Two layers, so one missing a secret is not enough to
//! leak it:
//!
//! 1. **Saved values.** Every secret vrelay keeps (the access and refresh
//!    tokens, the Courier token, the device key in the forms it could be
//!    printed in) is replaced wherever it appears, whatever surrounds it.
//! 2. **Patterns.** What looks like a secret is replaced even if vrelay did
//!    not save it: `Bearer`/`Basic` credentials, JWTs, well-known token
//!    prefixes (`ghp_`, `sk_live_`, `xoxb-`, …), and the value after any key
//!    whose name says it is secret (`token=`, `"refresh_token": "…"`,
//!    `Authorization: …`, `password: …`).
//!
//! It errs towards hiding too much: a diagnostic line that loses a word is
//! cheap, a token in a frame is not.

/// What a secret is replaced with.
pub const MARK: &str = "[REDACTED]";

/// Saved values shorter than this are not matched on their own (a short one
/// would match ordinary words); the patterns still cover them.
pub const MIN_SAVED_LEN: usize = 8;

/// Words that, inside a key's name, mark its value as secret.
const SECRET_KEYS: &[&str] = &[
    "token",
    "secret",
    "passw",
    "apikey",
    "api_key",
    "api-key",
    "authorization",
    "cookie",
    "private",
    "credential",
    "verifier",
    "signature",
];

/// Keys whose value runs to the end of the line (`Authorization: Bearer x`
/// is one value, not the word `Bearer`).
const WHOLE_LINE_KEYS: &[&str] = &["authorization", "cookie"];

/// Prefixes of well-known token formats; the rest of the word is the token.
const TOKEN_PREFIXES: &[&str] = &[
    "ghp_",
    "gho_",
    "ghs_",
    "ghu_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "sk_live_",
    "sk_test_",
    "rk_live_",
    "rk_test_",
    "sk-ant-",
    "xoxa-",
    "xoxb-",
    "xoxp-",
    "xoxs-",
    "AKIA",
];

/// The longest value a key pattern replaces (a runaway match stops here).
const MAX_VALUE: usize = 4096;

/// `text` with the `saved` secrets and anything that looks like a secret
/// replaced by [`MARK`].
pub fn redact(text: &str, saved: &[String]) -> String {
    let mut saved: Vec<&str> = saved
        .iter()
        .map(|s| s.as_str())
        .filter(|s| s.len() >= MIN_SAVED_LEN)
        .collect();
    // Longest first, so a secret that contains another goes whole.
    saved.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let mut out = text.to_string();
    for s in saved {
        if out.contains(s) {
            out = out.replace(s, MARK);
        }
    }
    redact_patterns(&out)
}

/// The forms a raw key could be printed in: hex (both cases) and base64
/// (standard and URL-safe, padded and not).
pub fn key_forms(bytes: &[u8]) -> Vec<String> {
    use base64::Engine;
    use std::fmt::Write;
    if bytes.is_empty() {
        return Vec::new();
    }
    let mut hex = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(hex, "{b:02x}");
    }
    let e = base64::engine::general_purpose::STANDARD;
    let e_np = base64::engine::general_purpose::STANDARD_NO_PAD;
    let u = base64::engine::general_purpose::URL_SAFE;
    let u_np = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    vec![
        hex.to_ascii_uppercase(),
        hex,
        e.encode(bytes),
        e_np.encode(bytes),
        u.encode(bytes),
        u_np.encode(bytes),
    ]
}

/// Only the pattern layer (no saved values).
pub fn redact_patterns(t: &str) -> String {
    let b = t.as_bytes();
    // ASCII lowercasing keeps every byte where it was.
    let lower = t.to_ascii_lowercase();
    let lb = lower.as_bytes();
    let mut out = String::with_capacity(t.len());
    let mut copied = 0;
    let mut i = 0;
    while i < b.len() {
        if !t.is_char_boundary(i) || !starts_word(b, i) {
            i += 1;
            continue;
        }
        let hit = scheme(lb, i)
            .or_else(|| prefixed(b, i))
            .or_else(|| jwt(b, i))
            .or_else(|| key_value(b, lb, i));
        match hit {
            Some((keep, end)) => {
                out.push_str(&t[copied..keep]);
                out.push_str(MARK);
                copied = end;
                i = end;
            }
            None => i += 1,
        }
    }
    out.push_str(&t[copied..]);
    out
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn starts_word(b: &[u8], i: usize) -> bool {
    i == 0 || !is_word(b[i - 1])
}

/// Where the run of bytes from `i` that `f` accepts ends (at most `max`).
fn run(b: &[u8], i: usize, max: usize, f: impl Fn(u8) -> bool) -> usize {
    let mut j = i;
    while j < b.len() && j - i < max && f(b[j]) {
        j += 1;
    }
    j
}

fn blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

fn credential_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || b"._~+/=-".contains(&c)
}

fn b64url_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'_'
}

/// `Bearer <credential>` and `Basic <credential>`: keeps the word.
fn scheme(lb: &[u8], i: usize) -> Option<(usize, usize)> {
    let word = ["bearer", "basic"]
        .iter()
        .find(|w| lb[i..].starts_with(w.as_bytes()))?;
    let w_end = i + word.len();
    if lb.get(w_end).is_some_and(|c| is_word(*c)) {
        return None;
    }
    let v = run(lb, w_end, 8, blank);
    if v == w_end {
        return None;
    }
    let end = run(lb, v, MAX_VALUE, credential_byte);
    (end - v >= 8).then_some((v, end))
}

/// A well-known token prefix and the rest of its word: all of it goes.
fn prefixed(b: &[u8], i: usize) -> Option<(usize, usize)> {
    let p = TOKEN_PREFIXES
        .iter()
        .find(|p| b[i..].starts_with(p.as_bytes()))?;
    let start = i + p.len();
    let end = run(b, start, MAX_VALUE, b64url_byte);
    (end - start >= 8).then_some((i, end))
}

/// A JSON Web Token: `eyJ…` header, payload, and (maybe empty) signature.
fn jwt(b: &[u8], i: usize) -> Option<(usize, usize)> {
    if !b[i..].starts_with(b"eyJ") {
        return None;
    }
    let h = run(b, i, MAX_VALUE, b64url_byte);
    if h - i < 10 || b.get(h) != Some(&b'.') {
        return None;
    }
    let p = run(b, h + 1, MAX_VALUE, b64url_byte);
    if p - (h + 1) < 2 || b.get(p) != Some(&b'.') {
        return None;
    }
    let s = run(b, p + 1, MAX_VALUE, b64url_byte);
    Some((i, s))
}

/// `key=value`, `key: value`, `"key": "value"` where the key's name says it
/// is secret: keeps the key and what joins it, replaces the value.
fn key_value(b: &[u8], lb: &[u8], i: usize) -> Option<(usize, usize)> {
    let key_end = run(b, i, 64, |c| is_word(c) || c == b'-' || c == b'.');
    if key_end == i {
        return None;
    }
    let key = &lb[i..key_end];
    if !SECRET_KEYS
        .iter()
        .any(|k| key.windows(k.len()).any(|w| w == k.as_bytes()))
    {
        return None;
    }
    let whole_line = WHOLE_LINE_KEYS
        .iter()
        .any(|k| key.windows(k.len()).any(|w| w == k.as_bytes()));
    let mut j = key_end;
    if matches!(b.get(j), Some(b'"' | b'\'')) {
        j += 1;
    }
    let j = run(b, j, 8, blank);
    if !matches!(b.get(j), Some(b'=' | b':')) {
        return None;
    }
    let mut v = run(b, j + 1, 8, blank);
    let quote = match b.get(v) {
        Some(q @ (b'"' | b'\'')) => {
            v += 1;
            Some(*q)
        }
        _ => None,
    };
    // A nested object or list is not one value: its own keys are checked.
    if quote.is_none() && matches!(b.get(v), Some(b'{' | b'[')) {
        return None;
    }
    let end = match quote {
        Some(q) => run(b, v, MAX_VALUE, |c| c != q && c != b'\n'),
        None if whole_line => run(b, v, MAX_VALUE, |c| !b"\"'\r\n".contains(&c)),
        None => run(b, v, MAX_VALUE, |c| {
            !c.is_ascii_whitespace() && !b"\"',;&)]}".contains(&c)
        }),
    };
    (end > v).then_some((v, end))
}

#[cfg(test)]
#[path = "redact_tests.rs"]
mod tests;
