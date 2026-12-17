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

//! Freefall's `redact.py`: what keeps a key out of an error the user sees.
//! Provider errors echo what they were sent (a key in a header, a signed
//! URL), so every message a model call fails with passes through here.
//!
//! - `redact`: the configured keys' values, URL credentials, and known token
//!   shapes (Bearer and other Authorization values, `?key=`, `sk-...`,
//!   Google keys, JWTs ...) become `[redacted]`.
//! - `scrub_long_tokens`: a key of no known shape, found by how random its
//!   longest piece looks; request and trace ids a user quotes to support are
//!   kept.
//! - `error_line`: `error_text` for a message the brain shows: redacted,
//!   every URL cut to its scheme and host, on one line, at most 300 characters.
//!
//! Python also scrubs the passwords of the proxies in use; the Rust brain
//! sends no request through a proxy, so it has none to scrub.

use fancy_regex::{Captures, Regex};
use std::sync::LazyLock;

pub const MARK: &str = "[redacted]";

/// redact() looks at this much of a text (characters) and drops the rest.
const MAX_SCAN: usize = 64 * 1024;
/// Shorter values are not keys and would scrub ordinary words.
const MIN_SECRET_LEN: usize = 8;
const SECRET_SUFFIXES: [&str; 4] = ["_API_KEY", "_KEY", "_TOKEN", "_SECRET"];
const AUTH_SCHEMES: &str = r"(?:Token|ApiKey|API-Key|OAuth|Digest|Negotiate|Hawk|Mutual|HOBA|MAC|HMAC|AWS4-HMAC-SHA256|SCRAM-SHA-[0-9]+)";

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

/// `pattern.sub(f, text)`. A match the engine gives up on (its backtracking
/// limit) scrubs the whole text: a key must never get through unread.
fn sub(pattern: &Regex, text: &str, f: impl FnMut(&Captures<'_, str>) -> String) -> String {
    match pattern.try_replacen(text, 0, f) {
        Ok(out) => out.into_owned(),
        Err(_) => MARK.to_string(),
    }
}

fn first_chars(text: &str, n: usize) -> &str {
    match text.char_indices().nth(n) {
        Some((at, _)) => &text[..at],
        None => text,
    }
}

/// The values of every key env var that is set, longest first: the names
/// Freefall knows (`config.DEFAULT_KEY_ENVS`) and any name ending in
/// _API_KEY, _KEY, _TOKEN or _SECRET.
pub fn configured_secrets<'a>(env: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<String> {
    let known: Vec<&str> = super::KEY_ENVS
        .iter()
        .flat_map(|(_, names)| names.iter().copied())
        .collect();
    let mut values: Vec<String> = env
        .into_iter()
        .filter(|(name, value)| {
            value.chars().count() >= MIN_SECRET_LEN
                && (known.contains(name)
                    || SECRET_SUFFIXES
                        .iter()
                        .any(|s| name.to_uppercase().ends_with(s)))
        })
        .map(|(_, v)| v.to_string())
        .collect();
    values.sort();
    values.dedup();
    values.sort_by_key(|v| std::cmp::Reverse(v.chars().count()));
    values
}

/// `user:password@` in a URL token: from the first `://` to the last `@`.
fn scrub_url_credentials(token: &str) -> String {
    let Some(start) = token.find("://") else {
        return token.to_string();
    };
    match token.rfind('@') {
        Some(at) if at >= start + 3 => format!("{}://{MARK}{}", &token[..start], &token[at..]),
        _ => token.to_string(),
    }
}

/// What a pattern's match becomes: group 1 and the mark (with a space
/// between for "Bearer <token>"), or the mark alone.
enum Repl {
    Keep(&'static str),
    Mark,
}
use Repl::{Keep, Mark};

static PATTERNS: LazyLock<Vec<(Regex, Repl)>> = LazyLock::new(|| {
    vec![
        (
            re(r"(?i)\b(Bearer|Basic)\s+[A-Za-z0-9._~+/=\-]{6,}"),
            Keep(" "),
        ),
        (
            re(&format!(
                r#"(?i)(authorization"?\s*[:=]\s*"?{AUTH_SCHEMES}\s+)[^\s"',;&}}]{{6,}}"#
            )),
            Keep(""),
        ),
        (
            re(&format!(
                r#"(?i)(authorization"?\s*[:=]\s*"?)(?!\s*(?:(?:Bearer|Basic)|{AUTH_SCHEMES})\b)[^\r\n"']+"#
            )),
            Keep(""),
        ),
        (
            re(concat!(
                r"(?i)([?&;](?:key|api[_-]?key|apikey|access[_-]?token|token|secret|sig|signature",
                r"|x-amz-signature|x-amz-security-token|x-amz-credential|x-goog-signature|x-goog-credential)=)",
                r#"[^&\s"'<>]+"#
            )),
            Keep(""),
        ),
        (
            re(&format!(
                r#"(?i)((?:x-goog-api-key|x-api-key|api[_-]?key|access[_-]?token|authorization)"?\s*[:=]\s*"?)(?!Bearer\b|Basic\b|{AUTH_SCHEMES}\b)[^\s"',;&}}]{{6,}}"#
            )),
            Keep(""),
        ),
        (
            re(
                r#"(?i)(\b(?:signature|accountkey|sharedaccesskey|sharedaccesssignature)"?\s*=\s*"?)[^\s"',;&}]{6,}"#,
            ),
            Keep(""),
        ),
        (re(r"\bsk-[A-Za-z0-9_\-]{8,}"), Mark),
        (re(r"\bxox[abposr]-[A-Za-z0-9\-]{8,}"), Mark),
        (re(r"\bvck_[A-Za-z0-9_\-]{16,}"), Mark),
        (re(r"\bAIza[0-9A-Za-z_\-]{30,}"), Mark),
        (
            re(r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{4,}\.[A-Za-z0-9_-]{4,}"),
            Mark,
        ),
    ]
});
static TOKEN: LazyLock<Regex> = LazyLock::new(|| re(r"\S+"));

/// `text` with the `secrets` (`configured_secrets`), URL credentials and
/// token shapes scrubbed.
pub fn redact(text: &str, secrets: &[String]) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut text = first_chars(text, MAX_SCAN).to_string();
    // Longest first: a short value that prefixes a longer one would leave
    // the longer one's tail visible.
    for value in secrets {
        if text.contains(value.as_str()) {
            text = text.replace(value.as_str(), MARK);
        }
    }
    if text.contains("://") {
        text = sub(&TOKEN, &text, |c| scrub_url_credentials(&c[0]));
    }
    for (pattern, repl) in PATTERNS.iter() {
        text = sub(pattern, &text, |c| match repl {
            Keep(sep) => format!("{}{sep}{MARK}", &c[1]),
            Mark => MARK.to_string(),
        });
    }
    text
}

static KEYISH_RUN: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?<![A-Za-z0-9_\-*+/=])[A-Za-z0-9_\-*+/=]{12,}(?![A-Za-z0-9_\-*+/=])"));
static SUPPORT_ID: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(?:req_|gen-)[A-Za-z0-9]"));
static ID_LABEL: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"(?i)\b(?:request[\s_-]?id|cf[\s_-]?ray|trace[\s_-]?id|trace|correlation[\s_-]?id)",
        r#"["']?\s*(?:[:=]|is)?\s*["'`(]?\s*$"#
    ))
});
/// A key's random part; model ids, UUIDs and dates split shorter.
const LONG_PIECE: usize = 16;
/// Alphanumerics in a base64 secret (AWS: 40, Azure AccountKey: 86).
const BASE64_MIN: usize = 20;

/// A piece of a token that looks like the random part of a key: long,
/// letters and digits mixed, many distinct characters.
fn looks_random(piece: &str) -> bool {
    if piece.chars().count() < LONG_PIECE {
        return false;
    }
    let digits = piece.chars().filter(char::is_ascii_digit).count();
    let letters = piece.chars().filter(|c| c.is_alphabetic()).count();
    let mut distinct: Vec<char> = piece.chars().collect();
    distinct.sort_unstable();
    distinct.dedup();
    digits >= 2 && letters >= 2 && distinct.len() >= 10
}

/// A run with "+", "/" or "=" that reads as one base64 secret: random-looking,
/// and the kind of character (lower, upper, digit) changes often.
fn looks_base64(run: &str) -> bool {
    let compact: String = run.chars().filter(|c| c.is_alphanumeric()).collect();
    if compact.chars().count() < BASE64_MIN || !looks_random(&compact) {
        return false;
    }
    let kinds: Vec<u8> = compact
        .chars()
        .map(|c| {
            if c.is_ascii_digit() {
                b'd'
            } else if c.is_uppercase() {
                b'u'
            } else {
                b'l'
            }
        })
        .collect();
    let switches = kinds.windows(2).filter(|w| w[0] != w[1]).count();
    switches as f64 >= 0.3 * compact.chars().count() as f64
}

fn scrub_keyish(text: &str, start: usize, run: &str) -> String {
    let before = {
        let head = &text[..start];
        let n = head.chars().count();
        let skip = n.saturating_sub(40);
        match head.char_indices().nth(skip) {
            Some((at, _)) => &head[at..],
            None => "",
        }
    };
    if SUPPORT_ID.is_match(run).unwrap_or(false) || ID_LABEL.is_match(before).unwrap_or(false) {
        return run.to_string();
    }
    if run.contains("****") && run.chars().any(|c| c.is_ascii_alphanumeric()) {
        return MARK.to_string();
    }
    if run.split(['-', '_', '*', '+', '/', '=']).any(looks_random) {
        return MARK.to_string();
    }
    if run.contains(['+', '/', '=']) && looks_base64(run) {
        return MARK.to_string();
    }
    run.to_string()
}

/// `text` with key-like tokens of no known shape scrubbed.
pub fn scrub_long_tokens(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let text = first_chars(text, MAX_SCAN);
    sub(&KEYISH_RUN, text, |c| {
        let m = c.get(0).expect("the whole match");
        scrub_keyish(text, m.start(), m.as_str())
    })
}

/// `redact`, then `scrub_long_tokens`: for a provider's error message.
pub fn redact_provider_text(text: &str, secrets: &[String]) -> String {
    scrub_long_tokens(&redact(text, secrets))
}

static URL: LazyLock<Regex> = LazyLock::new(|| re(r#"\b[A-Za-z][A-Za-z0-9+.\-]*://[^\s'"<>]+"#));

/// Where `url` (as URL matched it) really ends, in characters: at a ")" that
/// closes a parenthesis opened before it, at a "(" it never closes, at a "("
/// or ")" in the host, and before trailing sentence punctuation.
fn url_end(url: &[char]) -> usize {
    let mut end = url.len();
    let find = |c: char, from: usize, to: usize| -> Option<usize> {
        (from..to.min(url.len())).find(|&i| url[i] == c)
    };
    let scheme = (0..url.len().saturating_sub(2))
        .find(|&i| url[i] == ':' && url[i + 1] == '/' && url[i + 2] == '/')
        .unwrap_or(0);
    let host_start = scheme + 3;
    let host_end = ['/', '?', '#']
        .iter()
        .filter_map(|&c| find(c, host_start, end))
        .min()
        .unwrap_or(end);
    if let Some(paren) = ['(', ')']
        .iter()
        .filter_map(|&c| find(c, host_start, host_end))
        .min()
    {
        end = paren;
    }
    let mut open_at: Vec<usize> = vec![];
    for (i, &ch) in url[..end].iter().enumerate() {
        if ch == '(' {
            open_at.push(i);
        } else if ch == ')' && open_at.pop().is_none() {
            // Closes a "(" before the URL: the URL ends here.
            end = i;
            break;
        }
    }
    if let Some(&first) = open_at.first()
        && first < end
    {
        end = first;
    }
    while end > 0 && ".,;:!?".contains(url[end - 1]) {
        end -= 1;
    }
    end
}

/// `urlsplit(url)` for what `url_origin` needs: scheme, hostname (lower
/// case, no brackets), port, and whether anything follows the host.
fn split(url: &str) -> Option<(String, String, Option<u16>, bool)> {
    let (scheme, rest) = url.split_once("://")?;
    let net_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (netloc, after) = rest.split_at(net_end);
    let hostport = netloc.rsplit_once('@').map_or(netloc, |(_, h)| h);
    let (host, port) = if let Some(inner) = hostport.strip_prefix('[') {
        let (h, tail) = inner.split_once(']')?;
        (h.to_string(), tail.strip_prefix(':'))
    } else {
        match hostport.split_once(':') {
            Some((h, p)) => (h.to_string(), Some(p)),
            None => (hostport.to_string(), None),
        }
    };
    let port = match port {
        None | Some("") => None,
        Some(p) => {
            // Python: an int in 0..=65535, else ValueError.
            let n: u32 = p
                .parse()
                .ok()
                .filter(|_| p.chars().all(|c| c.is_ascii_digit()))?;
            Some(u16::try_from(n).ok()?)
        }
    };
    // Anything after the host: a path other than "/", a query, a fragment.
    let (path, query, fragment) = {
        let (before_frag, fragment) = after.split_once('#').unwrap_or((after, ""));
        let (path, query) = before_frag.split_once('?').unwrap_or((before_frag, ""));
        (path, query, fragment)
    };
    let rest = !path.trim_matches('/').is_empty() || !query.is_empty() || !fragment.is_empty();
    Some((scheme.to_lowercase(), host.to_lowercase(), port, rest))
}

/// A URL cut to scheme://host[:port], with "/…" when it had more.
fn url_origin(whole: &str) -> String {
    let chars: Vec<char> = whole.chars().collect();
    let end = url_end(&chars);
    let mut url: String = chars[..end].iter().collect();
    let mut tail: String = chars[end..].iter().collect();
    if tail.contains("://") {
        tail = sub(&URL, &tail, |c| url_origin(&c[0]));
    }
    let scheme_end = url.find("://").unwrap_or(0);
    if let Some(at) = url.rfind('@')
        && at > scheme_end
    {
        url = format!("{}{}", &url[..scheme_end + 3], &url[at + 1..]);
    }
    match split(&url) {
        Some((scheme, host, port, rest)) if !host.is_empty() => {
            let port = port
                .filter(|p| *p != 0)
                .map(|p| format!(":{p}"))
                .unwrap_or_default();
            let rest = if rest { "/…" } else { "" };
            format!("{scheme}://{host}{port}{rest}{tail}")
        }
        _ => format!("[url]{tail}"),
    }
}

/// `error_text` for a message the brain shows: redacted, URLs cut to their
/// origin, whitespace collapsed to single spaces, at most `limit` characters.
pub fn error_line(text: &str, secrets: &[String], limit: usize) -> String {
    let text = sub(&URL, &redact(text, secrets), |c| url_origin(&c[0]));
    let one: Vec<&str> = text.split_whitespace().collect();
    first_chars(&one.join(" "), limit).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_configured_key_is_scrubbed_longest_first() {
        let secrets = configured_secrets([
            ("OPENAI_API_KEY", "abcdefgh"),
            ("MY_TOKEN", "abcdefghijkl"),
            ("HOME", "/Users/someone-long"),
            ("SHORT_KEY", "abc"),
        ]);
        assert_eq!(secrets, ["abcdefghijkl", "abcdefgh"]);
        assert_eq!(
            redact("x abcdefghijkl y abcdefgh", &secrets),
            "x [redacted] y [redacted]"
        );
    }

    #[test]
    fn urls_are_cut_to_their_origin() {
        assert_eq!(
            url_origin("https://h.example/a/b?c=d"),
            "https://h.example/…"
        );
        assert_eq!(
            url_origin("https://H.example:8443"),
            "https://h.example:8443"
        );
        assert_eq!(url_origin("https://h.example/x)"), "https://h.example/…)");
        assert_eq!(url_origin("https://h.example/."), "https://h.example.");
        assert_eq!(url_origin("http://[::1]:8000/v1"), "http://::1:8000/…");
    }
}
