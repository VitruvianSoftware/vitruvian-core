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

//! Typed text never reaches a file or a log: only its length and a kind.
//! Port of Freefall's `typed_text.py` (and `typed_kind` from `brain/loop.py`).

use std::sync::{LazyLock, Mutex};

use fancy_regex::{Captures, Regex};
use serde_json::Value;

pub const MAX_VALUES: usize = 512;
/// Values shorter than this are scrubbed only inside type lines.
pub const MIN_VALUE_CHARS: usize = 3;
/// Values shorter than this are scrubbed only as a whole word.
pub const WORD_ONLY_BELOW: usize = 6;
/// Kinds ordered weakest to strongest.
pub const KINDS: &[&str] = &["text", "payment", "credential", "password", "card number"];

struct State {
    /// Ordered oldest-first (matching Python `OrderedDict`).
    values: Vec<(String, &'static str)>,
    pattern: Option<Regex>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| {
    Mutex::new(State {
        values: Vec::new(),
        pattern: None,
    })
});

static TYPE_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(type|write)(\s*#\s*\d+)?(?:\s+|\s*:\s*)(["'“”‘’`])([^\r\n]*)"#)
        .expect("valid TYPE_LINE regex")
});

static TYPE_BARE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?m)(?:^|(?<=: )|(?<=  ))([\s>*`-]*)(type|write)(\s*#\s*\d+)?(?:\s*:\s*|\s+)(?![\[#"'“”‘’`])([^\r\n]+)"#,
    )
    .expect("valid TYPE_BARE regex")
});

static PLACEHOLDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[typed \d+ chars?: [a-z ]+\]$").expect("valid PLACEHOLDER"));

fn closing_quote(open: &str) -> char {
    match open {
        "\"" => '"',
        "'" => '\'',
        "“" | "”" => '”',
        "‘" | "’" => '’',
        "`" => '`',
        other => other.chars().next().unwrap_or('"'),
    }
}

fn kind_index(kind: &str) -> Option<usize> {
    KINDS.iter().position(|&k| k == kind)
}

fn luhn(digits: &str) -> bool {
    let mut total: u32 = 0;
    for (i, ch) in digits.chars().rev().enumerate() {
        let Some(mut d) = ch.to_digit(10) else {
            return false;
        };
        if i % 2 == 1 {
            d = if d > 4 { d * 2 - 9 } else { d * 2 };
        }
        total += d;
    }
    total.is_multiple_of(10)
}

/// `kind_of`: `"card number"` for a 13–19 digit Luhn-valid number, else `hint`
/// if it is in [`KINDS`], else `"text"`.
pub fn kind_of(value: &str, hint: &str) -> &'static str {
    let digits: String = value
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    let len = digits.len();
    if (13..=19).contains(&len) && digits.bytes().all(|b| b.is_ascii_digit()) && luhn(&digits) {
        return "card number";
    }
    match kind_index(hint) {
        Some(idx) => KINDS[idx],
        None => "text",
    }
}

/// `brain/loop.py` `typed_kind`: the kind of a typed value from the gate reason.
pub fn typed_kind(reason: Option<&str>) -> &'static str {
    let reason = reason.unwrap_or("");
    if reason.contains("password field") {
        "password"
    } else if reason.contains("credentials") {
        "credential"
    } else if reason.contains("payment") {
        "payment"
    } else {
        "text"
    }
}

fn known_kind(value: &str) -> &'static str {
    let hint = STATE
        .lock()
        .unwrap()
        .values
        .iter()
        .find(|(v, _)| v == value)
        .map(|(_, k)| *k)
        .unwrap_or("text");
    kind_of(value, hint)
}

/// `placeholder`: `[typed 12 chars: text]`.
pub fn placeholder(value: &str, kind: Option<&str>) -> String {
    let n = value.chars().count();
    let k = kind.unwrap_or_else(|| known_kind(value));
    format!("[typed {n} char{}: {k}]", if n == 1 { "" } else { "s" })
}

/// `remember`: scrub `value` from everything written from now on. A stronger
/// kind replaces a weaker one for the same value.
pub fn remember(value: &str, kind: &str) {
    if value.is_empty() {
        return;
    }
    let mut k = match kind_index(kind) {
        Some(idx) => KINDS[idx],
        None => "text",
    };
    let mut st = STATE.lock().unwrap();
    if let Some(pos) = st.values.iter().position(|(v, _)| v == value) {
        let (_, old) = st.values.remove(pos);
        if kind_index(old).unwrap_or(0) > kind_index(k).unwrap_or(0) {
            k = old;
        }
    }
    st.values.push((value.to_string(), k));
    while st.values.len() > MAX_VALUES {
        st.values.remove(0);
    }
    st.pattern = None;
}

/// `forget_all`: drop every remembered value (tests).
pub fn forget_all() {
    let mut st = STATE.lock().unwrap();
    st.values.clear();
    st.pattern = None;
}

fn value_pattern() -> Option<Regex> {
    let mut st = STATE.lock().unwrap();
    if st.pattern.is_none() {
        let mut eligible: Vec<&str> = st
            .values
            .iter()
            .map(|(v, _)| v.as_str())
            .filter(|v| v.chars().count() >= MIN_VALUE_CHARS)
            .collect();
        // Longest first, so a value holding a shorter one is replaced whole.
        eligible.sort_by_key(|v| std::cmp::Reverse(v.chars().count()));
        if eligible.is_empty() {
            return None;
        }
        let parts: Vec<String> = eligible
            .into_iter()
            .map(|v| {
                let escaped = fancy_regex::escape(v);
                if v.chars().count() < WORD_ONLY_BELOW {
                    format!(r"(?<!\w){escaped}(?!\w)")
                } else {
                    escaped.into_owned()
                }
            })
            .collect();
        st.pattern = Regex::new(&parts.join("|")).ok();
    }
    st.pattern.clone()
}

fn replace_line(caps: &Captures<'_, str>) -> String {
    let verb = caps.get(1).map_or("", |m| m.as_str());
    let el = caps.get(2).map_or("", |m| m.as_str());
    let quote = caps.get(3).map_or("\"", |m| m.as_str());
    let body = caps.get(4).map_or("", |m| m.as_str());
    let close = closing_quote(quote);
    let (value, tail) = match body.rfind(close) {
        Some(end) => (&body[..end], &body[end + close.len_utf8()..]),
        None => (body, ""),
    };
    if PLACEHOLDER.is_match(value.trim()).unwrap_or(false) {
        return caps.get(0).map_or("", |m| m.as_str()).to_string();
    }
    format!("{verb}{el} {}{tail}", placeholder(value, None))
}

/// `scrub`: replace every typed value in `text` with its placeholder.
pub fn scrub(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let out = TYPE_LINE
        .replace_all(text, replace_line)
        .into_owned();
    let out = TYPE_BARE
        .replace_all(&out, |caps: &Captures<'_, str>| {
            let lead = caps.get(1).map_or("", |m| m.as_str());
            let verb = caps.get(2).map_or("", |m| m.as_str());
            let el = caps.get(3).map_or("", |m| m.as_str());
            let body = caps.get(4).map_or("", |m| m.as_str());
            format!("{lead}{verb}{el} {}", placeholder(body, None))
        })
        .into_owned();
    match value_pattern() {
        Some(rx) => rx
            .replace_all(&out, |caps: &Captures<'_, str>| {
                placeholder(caps.get(0).map_or("", |m| m.as_str()), None)
            })
            .into_owned(),
        None => out,
    }
}

/// `scrub_obj`: apply [`scrub`] to every string in nested JSON objects and
/// arrays. Object keys and values under keys in `keep` stay untouched.
pub fn scrub_obj(obj: &Value, keep: &[&str]) -> Value {
    match obj {
        Value::String(s) => Value::String(scrub(s)),
        Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                if keep.contains(&k.as_str()) {
                    out.insert(k.clone(), v.clone());
                } else {
                    out.insert(k.clone(), scrub_obj(v, &[]));
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(|v| scrub_obj(v, &[])).collect()),
        other => other.clone(),
    }
}
