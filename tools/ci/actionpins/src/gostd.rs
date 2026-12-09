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

//! The pieces of Go's standard library actionpins.go leans on, on bytes the
//! way Go strings are: UTF-8 decoding (an invalid byte is one RuneError),
//! `strconv.Quote` (what `%q` prints), `strings.TrimSpace`, `bufio.Scanner`
//! line splitting, `path/filepath`, `os.Getwd` and `*os.PathError` text.

use std::path::Path;

pub use vitruvian_gocompat::goexec::clean;
pub use vitruvian_gocompat::gostd::{
    base_bytes as base, dir_bytes as dir, errno_text, is_print, is_space, join_bytes as join,
    path_error_bytes as path_error, quote_raw_bytes as quote,
};

const RUNE_ERROR: u32 = 0xFFFD;

/// `utf8.DecodeRune`: the rune and its width; (RuneError, 1) when invalid.
pub fn decode_rune(s: &[u8]) -> (u32, usize) {
    let (r, width) = vitruvian_gocompat::gostd::decode_rune(s);
    (r.map_or(RUNE_ERROR, |c| c as u32), width)
}

/// `utf8.DecodeLastRune`.
pub fn decode_last_rune(s: &[u8]) -> (u32, usize) {
    let end = s.len();
    if end == 0 {
        return (RUNE_ERROR, 0);
    }
    let last = s[end - 1];
    if last < 0x80 {
        return (last as u32, 1);
    }
    let lim = end.saturating_sub(4);
    let mut start = end - 1;
    while start > lim {
        start -= 1;
        if s[start] & 0xC0 != 0x80 {
            break;
        }
    }
    let (r, size) = decode_rune(&s[start..end]);
    if start + size != end {
        return (RUNE_ERROR, 1);
    }
    (r, size)
}

fn ascii_space(b: u8) -> bool {
    matches!(b, b'\t' | b'\n' | 0x0B | 0x0C | b'\r' | b' ')
}

fn trim_left_func(mut s: &[u8]) -> &[u8] {
    while !s.is_empty() {
        let (r, w) = decode_rune(s);
        if !is_space(r) {
            break;
        }
        s = &s[w..];
    }
    s
}

fn trim_right_func(mut s: &[u8]) -> &[u8] {
    while !s.is_empty() {
        let (r, w) = decode_last_rune(s);
        if !is_space(r) {
            break;
        }
        s = &s[..s.len() - w];
    }
    s
}

/// `strings.TrimSpace`.
pub fn trim_space(s: &[u8]) -> &[u8] {
    let mut start = 0;
    while start < s.len() {
        let c = s[start];
        if c >= 0x80 {
            return trim_right_func(trim_left_func(&s[start..]));
        }
        if !ascii_space(c) {
            break;
        }
        start += 1;
    }
    let mut stop = s.len();
    while stop > start {
        let c = s[stop - 1];
        if c >= 0x80 {
            return trim_right_func(&s[start..stop]);
        }
        if !ascii_space(c) {
            break;
        }
        stop -= 1;
    }
    &s[start..stop]
}

/// bufio.Scanner's buffer cap: a line this long or longer stops the scan.
pub const MAX_SCAN_TOKEN: usize = 64 * 1024;

/// `bufio.Scanner` with `ScanLines`: the lines, and whether a line too long
/// for its buffer ended the scan early.
pub fn scan_lines(data: &[u8]) -> (Vec<&[u8]>, bool) {
    let mut lines = Vec::new();
    let mut rest = data;
    while !rest.is_empty() {
        let (raw, next, newline) = match rest.iter().position(|&b| b == b'\n') {
            Some(at) => (&rest[..at], &rest[at + 1..], true),
            None => (rest, &rest[rest.len()..], false),
        };
        if raw.len() + usize::from(newline) > MAX_SCAN_TOKEN || raw.len() >= MAX_SCAN_TOKEN {
            return (lines, true);
        }
        lines.push(raw.strip_suffix(b"\r").unwrap_or(raw));
        rest = next;
    }
    (lines, false)
}

pub const ERR_TOO_LONG: &str = "bufio.Scanner: token too long";

pub fn as_path(bytes: &[u8]) -> &Path {
    use std::os::unix::ffi::OsStrExt;
    Path::new(std::ffi::OsStr::from_bytes(bytes))
}

/// `os.Getwd`: $PWD when it names the working directory, else getcwd.
pub fn getwd() -> Option<Vec<u8>> {
    vitruvian_gocompat::gostd::getwd_bytes().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_matches_go() {
        assert_eq!(quote(b"actions/checkout"), b"\"actions/checkout\"");
        assert_eq!(quote(b"a\"b\\c"), b"\"a\\\"b\\\\c\"");
        assert_eq!(quote(b"\x07\x0b\x01\x7f"), b"\"\\a\\v\\x01\\x7f\"");
        assert_eq!(quote(b"\xff\xc3"), b"\"\\xff\\xc3\"");
        assert_eq!(quote("é✓".as_bytes()), "\"é✓\"".as_bytes());
        assert_eq!(
            quote("\u{a0}\u{200b}\u{e0001}".as_bytes()),
            b"\"\\u00a0\\u200b\\U000e0001\""
        );
        assert_eq!(quote(b"\xed\xa0\x80"), b"\"\\xed\\xa0\\x80\"");
    }

    #[test]
    fn trim_space_matches_go() {
        assert_eq!(trim_space(b"  v7.0.1 \t"), b"v7.0.1");
        assert_eq!(trim_space("\u{a0}v1\u{3000}".as_bytes()), b"v1");
        assert_eq!(trim_space(b"\x0bv1\x0b"), b"v1");
        assert_eq!(trim_space(b"\xffv1 "), b"\xffv1");
        assert_eq!(trim_space(b""), b"");
    }

    #[test]
    fn scanner_lines() {
        assert_eq!(
            scan_lines(b"a\r\nb\n\nc").0,
            vec![&b"a"[..], b"b", b"", b"c"]
        );
        assert_eq!(scan_lines(b"a\n").0, vec![&b"a"[..]]);
        assert_eq!(scan_lines(b"a\r\r\n").0, vec![&b"a\r"[..]]);
        let ok = vec![b'x'; MAX_SCAN_TOKEN - 1];
        assert!(!scan_lines(&ok).1);
        let long = vec![b'x'; MAX_SCAN_TOKEN];
        assert!(scan_lines(&long).1);
    }

    #[test]
    fn paths_match_go() {
        assert_eq!(clean(b"a//b/../c/."), b"a/c");
        assert_eq!(clean(b"/../a"), b"/a");
        assert_eq!(clean(b"../../a"), b"../../a");
        assert_eq!(clean(b"a/b/.."), b"a");
        assert_eq!(clean(b"/a/.."), b"/");
        assert_eq!(clean(b"a/../.."), b"..");
        assert_eq!(clean(b"/x/./y//z/../w/"), b"/x/y/w");
        assert_eq!(clean(b""), b".");
        assert_eq!(
            join(&[b"/ws/", b".github/workflows"]),
            b"/ws/.github/workflows"
        );
        assert_eq!(join(&[b"", b""]), b"");
        assert_eq!(dir(b"/a/b"), b"/a");
        assert_eq!(dir(b"/"), b"/");
        assert_eq!(dir(b"a"), b".");
        assert_eq!(base(b"/a/b/"), b"b");
        assert_eq!(base(b"/"), b"/");
    }
}
