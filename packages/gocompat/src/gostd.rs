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

//! Shared Go standard-library helpers whose exact output or semantics Rust
//! ports depend on: `utf8.DecodeRune`, `unicode.IsPrint`/`IsSpace`,
//! `strconv.Quote`, Unix `path`/`filepath` (`Clean`, `Join`, `Dir`, `Base`),
//! `os.ReadFile`, `os.Getwd`, `syscall.Errno.Error()`, `*os.PathError`, and
//! `os.ProcessState.String()` formatting.

use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;

/// `utf8.DecodeRune`: the rune at the start of `b` and its width, or
/// `(None, 1)` for an invalid or truncated sequence — Go replaces each such
/// byte with U+FFFD, whereas Rust's `from_utf8_lossy` replaces a maximal
/// invalid prefix. Returns `(None, 0)` for an empty slice.
pub fn decode_rune(b: &[u8]) -> (Option<char>, usize) {
    if b.is_empty() {
        return (None, 0);
    }
    let b0 = b[0];
    if b0 < 0x80 {
        return (Some(b0 as char), 1);
    }
    let cont = |i: usize, lo: u8, hi: u8| -> bool { i < b.len() && b[i] >= lo && b[i] <= hi };
    let (n, lo, hi) = match b0 {
        0xC2..=0xDF => (2, 0x80, 0xBF),
        0xE0 => (3, 0xA0, 0xBF),
        0xE1..=0xEC | 0xEE..=0xEF => (3, 0x80, 0xBF),
        0xED => (3, 0x80, 0x9F),
        0xF0 => (4, 0x90, 0xBF),
        0xF1..=0xF3 => (4, 0x80, 0xBF),
        0xF4 => (4, 0x80, 0x8F),
        _ => return (None, 1),
    };
    if !cont(1, lo, hi) {
        return (None, 1);
    }
    for i in 2..n {
        if !cont(i, 0x80, 0xBF) {
            return (None, 1);
        }
    }
    match std::str::from_utf8(&b[..n]) {
        Ok(s) => (s.chars().next(), n),
        Err(_) => (None, 1),
    }
}

/// `filepath.Clean` / `path.Clean` (Unix).
pub fn clean(path: &str) -> String {
    // `goexec::clean` only splits and joins on ASCII `/` and `.`, so valid
    // UTF-8 input always produces valid UTF-8 output.
    String::from_utf8(crate::goexec::clean(path.as_bytes())).expect("clean preserves valid UTF-8")
}

/// `filepath.Join` / `path.Join` (Unix).
pub fn join(parts: &[&str]) -> String {
    let nonempty: Vec<&str> = parts.iter().copied().filter(|p| !p.is_empty()).collect();
    if nonempty.is_empty() {
        return String::new();
    }
    clean(&nonempty.join("/"))
}

/// `syscall.Errno.Error()`: Go's per-OS tables are `strerror(3)` with the
/// first letter lowered, derived from Rust's own error text by stripping
/// any trailing `" (os error N)"` suffix.
pub fn errno_text(e: &io::Error) -> String {
    let full = e.to_string();
    let msg = match full.rfind(" (os error ") {
        Some(i) => &full[..i],
        None => full.as_str(),
    };
    let mut cs = msg.chars();
    match cs.next() {
        Some(f) => f.to_lowercase().collect::<String>() + cs.as_str(),
        None => String::new(),
    }
}

/// `*os.PathError`'s text: `"<op> <path>: <errno>"`.
pub fn path_error(op: &str, path: &str, e: &io::Error) -> String {
    format!("{} {}: {}", op, path, errno_text(e))
}

/// `*os.PathError`'s text over raw byte paths: `<op> <path>: <errno>`.
pub fn path_error_bytes(op: &str, path: &[u8], err: &io::Error) -> Vec<u8> {
    let mut out = Vec::with_capacity(op.len() + 1 + path.len() + 2 + 32);
    out.extend_from_slice(op.as_bytes());
    out.push(b' ');
    out.extend_from_slice(path);
    out.extend_from_slice(b": ");
    out.extend_from_slice(errno_text(err).as_bytes());
    out
}

/// Go's `string([]byte)` / lossy UTF-8 conversion: each invalid byte becomes U+FFFD.
pub fn go_lossy(b: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(b) {
        return s.to_string();
    }
    let mut out = String::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let (r, n) = decode_rune(&b[i..]);
        out.push(r.unwrap_or('\u{FFFD}'));
        i += n;
    }
    out
}

fn in_table(table: &[(u32, u32)], r: u32) -> bool {
    table
        .binary_search_by(|&(lo, hi)| {
            if hi < r {
                std::cmp::Ordering::Less
            } else if lo > r {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// `strconv.IsPrint` for a code point (Unicode 15.0.0, matching Go 1.26).
pub fn is_print(r: u32) -> bool {
    in_table(crate::goprint::PRINTABLE, r)
}

/// `strconv.IsPrint` / `unicode.IsPrint` for a `char`.
pub fn is_print_char(c: char) -> bool {
    is_print(c as u32)
}

/// `unicode.IsSpace` for a code point (Unicode 15.0.0, matching Go 1.26).
pub fn is_space(r: u32) -> bool {
    in_table(crate::goprint::SPACE, r)
}

/// Append the escaped body of a single rune for `strconv.Quote` (no outer quotes).
pub fn push_escaped_rune(out: &mut String, c: char, quote: char) {
    if c == quote || c == '\\' {
        out.push('\\');
        out.push(c);
        return;
    }
    if is_print_char(c) {
        out.push(c);
        return;
    }
    match c {
        '\x07' => out.push_str("\\a"),
        '\x08' => out.push_str("\\b"),
        '\x0C' => out.push_str("\\f"),
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        '\t' => out.push_str("\\t"),
        '\x0B' => out.push_str("\\v"),
        _ => {
            let r = c as u32;
            if r < 0x20 || r == 0x7F {
                out.push_str(&format!("\\x{:02x}", r));
            } else if r < 0x10000 {
                out.push_str(&format!("\\u{:04x}", r));
            } else {
                out.push_str(&format!("\\U{:08x}", r));
            }
        }
    }
}

/// `strconv.Quote` over raw bytes (invalid UTF-8 bytes become `\xHH`).
pub fn quote_bytes(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len() + 2);
    out.push('"');
    let mut i = 0;
    while i < b.len() {
        let (r, n) = decode_rune(&b[i..]);
        match r {
            None => out.push_str(&format!("\\x{:02x}", b[i])),
            Some(c) => push_escaped_rune(&mut out, c, '"'),
        }
        i += n;
    }
    out.push('"');
    out
}

/// `strconv.Quote` of a string (`%q`).
pub fn quote(s: &str) -> String {
    quote_bytes(s.as_bytes())
}

/// `strconv.Quote` over raw bytes, returning UTF-8 bytes.
pub fn quote_raw_bytes(b: &[u8]) -> Vec<u8> {
    quote_bytes(b).into_bytes()
}

/// Go's `encoding/json` scanner `quoteChar`: a single byte widened to a rune.
pub fn quote_char(c: u8) -> String {
    if c == b'\'' {
        return "'\\''".to_string();
    }
    if c == b'"' {
        return "'\"'".to_string();
    }
    let mut s = String::new();
    push_escaped_rune(&mut s, c as char, '"');
    format!("'{}'", s)
}

/// `filepath.Dir` / `path.Dir` (Unix).
pub fn dir(path: &str) -> String {
    let i = path.rfind('/').map(|i| i + 1).unwrap_or(0);
    clean(&path[..i])
}

/// `filepath.Base` / `path.Base` (Unix).
pub fn base(path: &str) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let t = path.trim_end_matches('/');
    if t.is_empty() {
        return "/".to_string();
    }
    match t.rfind('/') {
        Some(i) => t[i + 1..].to_string(),
        None => t.to_string(),
    }
}

/// `filepath.Join` over raw byte paths (Unix).
pub fn join_bytes(parts: &[&[u8]]) -> Vec<u8> {
    let kept: Vec<&[u8]> = parts.iter().copied().filter(|p| !p.is_empty()).collect();
    if kept.is_empty() {
        return Vec::new();
    }
    crate::goexec::clean(&kept.join(&b'/'))
}

/// `filepath.Dir` over raw byte paths (Unix).
pub fn dir_bytes(path: &[u8]) -> Vec<u8> {
    let cut = path
        .iter()
        .rposition(|&b| b == b'/')
        .map(|i| i + 1)
        .unwrap_or(0);
    crate::goexec::clean(&path[..cut])
}

/// `filepath.Base` over raw byte paths (Unix).
pub fn base_bytes(path: &[u8]) -> Vec<u8> {
    if path.is_empty() {
        return b".".to_vec();
    }
    let mut p = path;
    while p.len() > 1 && p.ends_with(b"/") {
        p = &p[..p.len() - 1];
    }
    if p == b"/" {
        return b"/".to_vec();
    }
    match p.iter().rposition(|&b| b == b'/') {
        Some(i) => p[i + 1..].to_vec(),
        None => p.to_vec(),
    }
}

/// `os.ReadFile` with Go's error text (`"open P: ..."` or `"read P: ..."`).
pub fn read_file(path: &str) -> Result<Vec<u8>, (String, io::Error)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| (path_error("open", path, &e), e))?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)
        .map_err(|e| (path_error("read", path, &e), e))?;
    Ok(buf)
}

/// `os.Getwd` returning raw bytes: `$PWD` when it names the current directory, else `getcwd`.
pub fn getwd_bytes() -> Result<Vec<u8>, String> {
    let dot = std::fs::metadata(".").map_err(|e| path_error("stat", ".", &e))?;
    if let Some(pwd) = std::env::var_os("PWD") {
        let bytes = pwd.as_bytes();
        if bytes.first() == Some(&b'/') {
            if let Ok(d) = std::fs::metadata(&pwd) {
                if d.dev() == dot.dev() && d.ino() == dot.ino() {
                    return Ok(bytes.to_vec());
                }
            }
        }
    }
    std::env::current_dir()
        .map(|p| p.as_os_str().as_bytes().to_vec())
        .map_err(|e| format!("getwd: {}", errno_text(&e)))
}

/// `os.Getwd`: `$PWD` when it names the current directory, else `getcwd`.
pub fn getwd() -> Result<String, String> {
    getwd_bytes().map(|b| String::from_utf8_lossy(&b).into_owned())
}

#[cfg(target_os = "macos")]
const SIGNALS: [&str; 31] = [
    "hangup",
    "interrupt",
    "quit",
    "illegal instruction",
    "trace/BPT trap",
    "abort trap",
    "EMT trap",
    "floating point exception",
    "killed",
    "bus error",
    "segmentation fault",
    "bad system call",
    "broken pipe",
    "alarm clock",
    "terminated",
    "urgent I/O condition",
    "suspended (signal)",
    "suspended",
    "continued",
    "child exited",
    "stopped (tty input)",
    "stopped (tty output)",
    "I/O possible",
    "cputime limit exceeded",
    "filesize limit exceeded",
    "virtual timer expired",
    "profiling timer expired",
    "window size changes",
    "information request",
    "user defined signal 1",
    "user defined signal 2",
];

#[cfg(not(target_os = "macos"))]
const SIGNALS: [&str; 31] = [
    "hangup",
    "interrupt",
    "quit",
    "illegal instruction",
    "trace/breakpoint trap",
    "aborted",
    "bus error",
    "floating point exception",
    "killed",
    "user defined signal 1",
    "segmentation fault",
    "user defined signal 2",
    "broken pipe",
    "alarm clock",
    "terminated",
    "stack fault",
    "child exited",
    "continued",
    "stopped (signal)",
    "stopped",
    "stopped (tty input)",
    "stopped (tty output)",
    "urgent I/O condition",
    "CPU time limit exceeded",
    "file size limit exceeded",
    "virtual timer expired",
    "profiling timer expired",
    "window changed",
    "I/O possible",
    "power failure",
    "bad system call",
];

/// Go's `syscall.Signal.String()`.
pub fn signal_name(sig: i32) -> String {
    if sig >= 1 && (sig as usize) <= SIGNALS.len() {
        SIGNALS[sig as usize - 1].to_string()
    } else {
        format!("signal {}", sig)
    }
}

/// Go's `os.ProcessState.String()`, which is also an `*exec.ExitError`'s text.
pub fn exit_status_string(st: &ExitStatus) -> String {
    let mut res = if let Some(code) = st.code() {
        format!("exit status {}", code)
    } else if let Some(sig) = st.signal() {
        format!("signal: {}", signal_name(sig))
    } else {
        String::new()
    };
    if st.core_dumped() {
        res.push_str(" (core dumped)");
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ref_clean(path: &str) -> String {
        if path.is_empty() {
            return ".".into();
        }
        let rooted = path.starts_with('/');
        let mut out: Vec<&str> = Vec::new();
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    if let Some(last) = out.last() {
                        if *last != ".." {
                            out.pop();
                            continue;
                        }
                    }
                    if !rooted {
                        out.push("..");
                    }
                }
                p => out.push(p),
            }
        }
        let body = out.join("/");
        if rooted {
            format!("/{}", body)
        } else if body.is_empty() {
            ".".into()
        } else {
            body
        }
    }

    fn actionpins_decode_rune(s: &[u8]) -> (u32, usize) {
        const RUNE_ERROR: u32 = 0xFFFD;
        let Some(&b0) = s.first() else {
            return (RUNE_ERROR, 0);
        };
        if b0 < 0x80 {
            return (b0 as u32, 1);
        }
        let cont = |i: usize, lo: u8, hi: u8| s.get(i).filter(|&&b| b >= lo && b <= hi).copied();
        match b0 {
            0xC2..=0xDF => match cont(1, 0x80, 0xBF) {
                Some(b1) => ((((b0 & 0x1F) as u32) << 6) | (b1 & 0x3F) as u32, 2),
                None => (RUNE_ERROR, 1),
            },
            0xE0..=0xEF => {
                let (lo, hi) = match b0 {
                    0xE0 => (0xA0, 0xBF),
                    0xED => (0x80, 0x9F),
                    _ => (0x80, 0xBF),
                };
                match (cont(1, lo, hi), cont(2, 0x80, 0xBF)) {
                    (Some(b1), Some(b2)) => (
                        (((b0 & 0x0F) as u32) << 12)
                            | (((b1 & 0x3F) as u32) << 6)
                            | (b2 & 0x3F) as u32,
                        3,
                    ),
                    _ => (RUNE_ERROR, 1),
                }
            }
            0xF0..=0xF4 => {
                let (lo, hi) = match b0 {
                    0xF0 => (0x90, 0xBF),
                    0xF4 => (0x80, 0x8F),
                    _ => (0x80, 0xBF),
                };
                match (cont(1, lo, hi), cont(2, 0x80, 0xBF), cont(3, 0x80, 0xBF)) {
                    (Some(b1), Some(b2), Some(b3)) => (
                        (((b0 & 0x07) as u32) << 18)
                            | (((b1 & 0x3F) as u32) << 12)
                            | (((b2 & 0x3F) as u32) << 6)
                            | (b3 & 0x3F) as u32,
                        4,
                    ),
                    _ => (RUNE_ERROR, 1),
                }
            }
            _ => (RUNE_ERROR, 1),
        }
    }

    #[test]
    fn clean_matches_go() {
        for (input, want) in [
            ("", "."),
            ("/", "/"),
            ("//", "/"),
            (".", "."),
            ("..", ".."),
            ("...", "..."),
            (".a", ".a"),
            ("..a", "..a"),
            ("/..", "/"),
            ("a/..", "."),
            ("/a/..", "/"),
            ("a/../..", ".."),
            ("../a/..", ".."),
            ("a/../../b", "../b"),
            ("../..", "../.."),
            ("a/b/../..", "."),
            ("a/b/..", "a"),
            ("a/../b/./c//", "b/c"),
            ("a//b/./c/..", "a/b"),
            ("/../x", "/x"),
            ("/../a", "/a"),
            ("../../x", "../../x"),
            ("../../a", "../../a"),
            ("/x/./y//z/../w/", "/x/y/w"),
            ("/é/ñ/../ü", "/é/ü"),
        ] {
            assert_eq!(clean(input), want, "clean({input:?})");
            assert_eq!(clean(input), ref_clean(input), "ref parity for {input:?}");
        }
    }

    #[test]
    fn clean_matches_reference_on_generated_inputs() {
        const ALPHABET: [char; 4] = ['a', '/', '.', 'é'];
        let mut state: u64 = 0x5EED_CAFE_BABE_1234;
        let mut next = || -> u64 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            state
        };

        let mut input = String::with_capacity(24);
        for _ in 0..25_000 {
            let len = ((next() >> 32) % 13) as usize;
            input.clear();
            for _ in 0..len {
                let idx = ((next() >> 32) & 3) as usize;
                input.push(ALPHABET[idx]);
            }
            assert_eq!(clean(&input), ref_clean(&input), "clean({input:?})");
        }
    }

    #[test]
    fn join_matches_go() {
        assert_eq!(join(&[]), "");
        assert_eq!(join(&["", ""]), "");
        assert_eq!(join(&["", "a", "", "b"]), "a/b");
        assert_eq!(
            join(&["repo//x", "y.delivery.json"]),
            "repo/x/y.delivery.json"
        );
        assert_eq!(
            join(&["/ws/", ".github/workflows"]),
            "/ws/.github/workflows"
        );
        assert_eq!(join(&["a", "..", "b"]), "b");
        assert_eq!(join(&["a", ".."]), ".");
    }

    #[test]
    fn errno_text_is_go_shaped() {
        let e = io::Error::from_raw_os_error(2);
        assert_eq!(errno_text(&e), "no such file or directory");

        let with_suffix = io::Error::other("Permission denied (os error 13)");
        assert_eq!(errno_text(&with_suffix), "permission denied");

        let without_suffix = io::Error::other("Broken pipe");
        assert_eq!(errno_text(&without_suffix), "broken pipe");

        let empty = io::Error::other("");
        assert_eq!(errno_text(&empty), "");

        // When the marker appears more than once, strip from the last occurrence
        // (`rfind`), matching delivery/gen and delivery/orchestrate rather than
        // first-match (`find`).
        let double_marker =
            io::Error::other("Wrapped (os error 1): Permission denied (os error 13)");
        assert_eq!(
            errno_text(&double_marker),
            "wrapped (os error 1): Permission denied"
        );
    }

    #[test]
    fn path_error_matches_go() {
        let e = io::Error::from_raw_os_error(2);
        assert_eq!(
            path_error("open", "/nonexistent", &e),
            "open /nonexistent: no such file or directory"
        );

        let custom = io::Error::other("Permission denied (os error 13)");
        assert_eq!(
            path_error("chdir", "/tmp/secret", &custom),
            "chdir /tmp/secret: permission denied"
        );
    }

    #[test]
    fn decode_rune_matches_go() {
        // Every valid Unicode scalar value encodes and decodes identically.
        let mut buf = [0u8; 4];
        for cp in 0u32..=0x10FFFF {
            if let Some(c) = char::from_u32(cp) {
                let encoded = c.encode_utf8(&mut buf).as_bytes();
                assert_eq!(
                    decode_rune(encoded),
                    (Some(c), encoded.len()),
                    "decode_rune U+{cp:04X}"
                );
                assert_eq!(
                    actionpins_decode_rune(encoded),
                    (c as u32, encoded.len()),
                    "actionpins parity U+{cp:04X}"
                );
            }
        }

        // Empty input.
        assert_eq!(decode_rune(b""), (None, 0));
        assert_eq!(actionpins_decode_rune(b""), (0xFFFD, 0));

        // Literal U+FFFD is valid 3-byte UTF-8 (distinct from invalid 1-byte errors).
        assert_eq!(decode_rune(b"\xef\xbf\xbd"), (Some('\u{FFFD}'), 3));
        assert_eq!(actionpins_decode_rune(b"\xef\xbf\xbd"), (0xFFFD, 3));

        // Invalid lead bytes.
        for lead in (0x80u8..=0xC1).chain(0xF5..=0xFF) {
            assert_eq!(decode_rune(&[lead, 0x80, 0x80, 0x80]), (None, 1));
            assert_eq!(
                actionpins_decode_rune(&[lead, 0x80, 0x80, 0x80]),
                (0xFFFD, 1)
            );
        }

        // Truncated, overlong, surrogate, and >U+10FFFF sequences.
        for bad in [
            &b"\xc2"[..],
            b"\xe2\x82",
            b"\xe2\x82a",
            b"\xf0\x90\x80",
            b"\xc0\x80",
            b"\xc1\xbf",
            b"\xe0\x9f\xbf",
            b"\xf0\x8f\xbf\xbf",
            b"\xed\xa0\x80",
            b"\xed\xbf\xbf",
            b"\xf4\x90\x80\x80",
        ] {
            assert_eq!(decode_rune(bad), (None, 1), "bad={bad:02x?}");
            assert_eq!(actionpins_decode_rune(bad), (0xFFFD, 1), "bad={bad:02x?}");
        }

        // Byte-by-byte Go-style lossy progression from delivery/gen.
        assert_eq!(go_lossy(b"\xe2\x82a"), "\u{FFFD}\u{FFFD}a");
        assert_eq!(go_lossy(b"plain utf8 \xc3\xa9"), "plain utf8 \u{00e9}");
    }

    #[test]
    fn quote_and_print_match_go() {
        assert_eq!(quote("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
        assert_eq!(quote("é\u{a0}\u{200b}"), "\"é\\u00a0\\u200b\"");
        assert_eq!(quote("\u{10fffd}"), "\"\\U0010fffd\"");
        assert_eq!(quote_bytes(b"a\xffb"), "\"a\\xffb\"");
        assert_eq!(
            quote_raw_bytes(b"actions/checkout"),
            b"\"actions/checkout\""
        );
        assert_eq!(
            quote_raw_bytes(b"\x07\x0b\x01\x7f"),
            b"\"\\a\\v\\x01\\x7f\""
        );
        assert_eq!(quote_raw_bytes(b"\xed\xa0\x80"), b"\"\\xed\\xa0\\x80\"");
        assert_eq!(quote_bytes(b"\xef\xbf\xbd"), "\"\u{FFFD}\"");

        assert_eq!(quote_char(b'x'), "'x'");
        assert_eq!(quote_char(0xEF), "'ï'");
        assert_eq!(quote_char(0x80), "'\\u0080'");
        assert_eq!(quote_char(0xAD), "'\\u00ad'");
        assert_eq!(quote_char(b'\''), "'\\''");
        assert_eq!(quote_char(b'"'), "'\"'");
        for b in 0u8..=255 {
            let expected = match b {
                b'\'' => "'\\''".to_string(),
                b'"' => "'\"'".to_string(),
                b'\\' => "'\\\\'".to_string(),
                0x07 => "'\\a'".to_string(),
                0x08 => "'\\b'".to_string(),
                b'\t' => "'\\t'".to_string(),
                b'\n' => "'\\n'".to_string(),
                0x0b => "'\\v'".to_string(),
                0x0c => "'\\f'".to_string(),
                b'\r' => "'\\r'".to_string(),
                _ if b < 0x20 || b == 0x7f => format!("'\\x{:02x}'", b),
                _ if b < 0x7f => format!("'{}'", b as char),
                _ if b <= 0xa0 || b == 0xad => format!("'\\u{:04x}'", b),
                _ => format!("'{}'", char::from(b)),
            };
            assert_eq!(quote_char(b), expected, "quote_char({b:#04x})");
        }

        assert!(is_print_char('é'));
        assert!(!is_print(0x0378));
        assert!(is_space('\u{3000}' as u32));
        assert!(!is_space('a' as u32));
    }

    #[test]
    fn paths_read_and_signals_match_go() {
        assert_eq!(dir("a/b/c.yaml"), "a/b");
        assert_eq!(dir("c.yaml"), ".");
        assert_eq!(base(""), ".");
        assert_eq!(base("///"), "/");
        assert_eq!(base("a/b/"), "b");

        assert_eq!(join_bytes(&[b"", b""]), b"");
        assert_eq!(
            join_bytes(&[b"/ws/", b".github/workflows"]),
            b"/ws/.github/workflows"
        );
        assert_eq!(dir_bytes(b"/a/b"), b"/a");
        assert_eq!(dir_bytes(b"/"), b"/");
        assert_eq!(dir_bytes(b"a"), b".");
        assert_eq!(base_bytes(b"/a/b/"), b"b");
        assert_eq!(base_bytes(b"/"), b"/");
        assert_eq!(base_bytes(b""), b".");

        let e = io::Error::from_raw_os_error(2);
        assert_eq!(
            path_error_bytes("open", b"/missing", &e),
            b"open /missing: no such file or directory"
        );
        assert!(read_file("/definitely/not/here").is_err());

        assert!(getwd().is_ok());
        assert!(getwd_bytes().is_ok());
        assert_eq!(signal_name(9), "killed");
        assert_eq!(signal_name(999), "signal 999");
    }
}
