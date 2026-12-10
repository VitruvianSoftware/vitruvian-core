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

//! Python's string semantics where Rust's differ: what counts as whitespace,
//! a decimal digit or a line break, how `repr` quotes, how floats print, and
//! how `round` breaks ties. Tables are Unicode 15.0, as in Python 3.12.

/// The first code point of every run of ten Nd (decimal) digits.
const DIGIT_ZEROS: [u32; 68] = [
    0x30, 0x660, 0x6F0, 0x7C0, 0x966, 0x9E6, 0xA66, 0xAE6, 0xB66, 0xBE6, 0xC66, 0xCE6, 0xD66,
    0xDE6, 0xE50, 0xED0, 0xF20, 0x1040, 0x1090, 0x17E0, 0x1810, 0x1946, 0x19D0, 0x1A80, 0x1A90,
    0x1B50, 0x1BB0, 0x1C40, 0x1C50, 0xA620, 0xA8D0, 0xA900, 0xA9D0, 0xA9F0, 0xAA50, 0xABF0, 0xFF10,
    0x104A0, 0x10D30, 0x11066, 0x110F0, 0x11136, 0x111D0, 0x112F0, 0x11450, 0x114D0, 0x11650,
    0x116C0, 0x11730, 0x118E0, 0x11950, 0x11C50, 0x11D50, 0x11DA0, 0x11F50, 0x16A60, 0x16AC0,
    0x16B50, 0x1D7CE, 0x1D7D8, 0x1D7E2, 0x1D7EC, 0x1D7F6, 0x1E140, 0x1E2F0, 0x1E4F0, 0x1E950,
    0x1FBF0,
];

/// The value of a decimal digit as Python's `\d` and `int()` read it, by code point.
pub fn decimal_cp(cp: u32) -> Option<u32> {
    // The table is sorted: the last zero at or below cp is the candidate.
    let idx = DIGIT_ZEROS.partition_point(|&z| z <= cp);
    if idx == 0 {
        return None;
    }
    let zero = DIGIT_ZEROS[idx - 1];
    if cp - zero < 10 {
        Some(cp - zero)
    } else {
        None
    }
}

/// The value of a decimal digit as Python's `\d` and `int()` read it.
pub fn decimal_value(c: char) -> Option<u32> {
    decimal_cp(c as u32)
}

/// `chr(cp).isspace()`, which is also what `\s` matches in a str pattern.
pub fn is_space_cp(cp: u32) -> bool {
    in_ranges(crate::unicode_tables::SPACE, cp)
}

/// `str.isspace()`, which is also what `\s` matches in a str pattern.
pub fn is_space(c: char) -> bool {
    matches!(
        c as u32,
        0x09..=0x0D
            | 0x1C..=0x20
            | 0x85
            | 0xA0
            | 0x1680
            | 0x2000..=0x200A
            | 0x2028
            | 0x2029
            | 0x202F
            | 0x205F
            | 0x3000
    )
}

/// `\w` in a str pattern, by code point.
pub fn is_word_cp(cp: u32) -> bool {
    in_ranges(crate::unicode_tables::WORD, cp)
}

/// `\w` in a str pattern.
pub fn is_word(c: char) -> bool {
    is_word_cp(c as u32)
}

/// `str.isdecimal()` of one character, which is also `\d`.
pub fn is_decimal(c: char) -> bool {
    in_ranges(crate::unicode_tables::DECIMAL, c as u32)
}

/// `str.isdigit()` of one character.
pub fn is_digit(c: char) -> bool {
    in_ranges(crate::unicode_tables::DIGIT, c as u32)
}

/// `str.strip()` with no argument.
pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// `str.lstrip()` with no argument.
pub fn lstrip(s: &str) -> &str {
    s.trim_start_matches(is_space)
}

/// `str.rstrip()` with no argument.
pub fn rstrip(s: &str) -> &str {
    s.trim_end_matches(is_space)
}

/// Whether `c` ends a line for `str.splitlines`.
pub fn is_line_break(c: char) -> bool {
    matches!(
        c as u32,
        0x0A | 0x0B | 0x0C | 0x0D | 0x1C | 0x1D | 0x1E | 0x85 | 0x2028 | 0x2029
    )
}

/// `str.splitlines(keepends)`.
pub fn splitlines(s: &str, keepends: bool) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if is_line_break(c) {
            let mut end = i + 1;
            if c == '\r' && i + 1 < chars.len() && chars[i + 1] == '\n' {
                end += 1;
            }
            let stop = if keepends { end } else { i };
            out.push(chars[start..stop].iter().collect());
            start = end;
            i = end;
        } else {
            i += 1;
        }
    }
    if start < chars.len() {
        out.push(chars[start..].iter().collect());
    }
    out
}

/// `str.splitlines(keepends=True)`.
pub fn splitlines_keepends(s: &str) -> Vec<String> {
    splitlines(s, true)
}

/// `str.splitlines()` returning slices without line endings.
pub fn splitlines_slices(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if is_line_break(c) {
            out.push(&s[start..i]);
            let mut next = i + c.len_utf8();
            if c == '\r' {
                if let Some(&(j, '\n')) = it.peek() {
                    it.next();
                    next = j + 1;
                }
            }
            start = next;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// The first element of `str.splitlines()` (no ends), or "" for "".
pub fn first_line(s: &str) -> String {
    match splitlines_keepends(s).into_iter().next() {
        None => String::new(),
        Some(line) => line.trim_end_matches(is_line_break).to_string(),
    }
}

/// `chr(cp).isprintable()`.
pub fn is_printable_cp(cp: u32) -> bool {
    in_ranges(crate::unicode_tables::PRINTABLE, cp)
}

/// `str.isprintable()` for one character, from Python's own table: what
/// `repr()` leaves as it is rather than escaping.
pub fn is_printable(c: char) -> bool {
    is_printable_cp(c as u32)
}

/// Whether `cp` falls in one of the sorted, inclusive `ranges`.
pub fn in_ranges(ranges: &[(u32, u32)], cp: u32) -> bool {
    ranges
        .binary_search_by(|&(lo, hi)| {
            if hi < cp {
                std::cmp::Ordering::Less
            } else if lo > cp {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// One character's full case mapping in Python 3.12: one character (itself
/// when the mapping leaves it alone) or several, like `"ß".upper() == "SS"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseMapped {
    One(char),
    Many(&'static str),
}

impl CaseMapped {
    /// Appends the mapped characters to `out`.
    pub fn push_to(self, out: &mut String) {
        match self {
            CaseMapped::One(c) => out.push(c),
            CaseMapped::Many(s) => out.push_str(s),
        }
    }
}

impl std::fmt::Display for CaseMapped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            CaseMapped::One(c) => write!(f, "{c}"),
            CaseMapped::Many(s) => f.write_str(s),
        }
    }
}

/// A case map from crate::unicode_tables: the several-character list first,
/// then the one run whose span can hold `c`.
fn case_map(
    runs: &[(u32, u32, u32, i32)],
    many: &'static [(u32, &'static str)],
    c: char,
) -> CaseMapped {
    let cp = c as u32;
    if let Ok(i) = many.binary_search_by_key(&cp, |&(k, _)| k) {
        return CaseMapped::Many(many[i].1);
    }
    let i = runs.partition_point(|&(start, ..)| start <= cp);
    if i > 0 {
        let (start, end, step, delta) = runs[i - 1];
        if cp <= end && (cp - start) % step == 0 {
            let mapped = cp.wrapping_add_signed(delta);
            return CaseMapped::One(char::from_u32(mapped).expect("case maps to a scalar value"));
        }
    }
    CaseMapped::One(c)
}

/// `c.lower()` for one character (the final-sigma rule needs its neighbours).
pub fn lower_full(c: char) -> CaseMapped {
    use crate::unicode_tables::{LOWER_MANY, LOWER_RUNS};
    case_map(LOWER_RUNS, LOWER_MANY, c)
}

/// `c.upper()` for one character.
pub fn upper_full(c: char) -> CaseMapped {
    use crate::unicode_tables::{UPPER_MANY, UPPER_RUNS};
    case_map(UPPER_RUNS, UPPER_MANY, c)
}

/// `c.title()` for one character: what `capitalize()` makes the first one.
pub fn title_full(c: char) -> CaseMapped {
    use crate::unicode_tables::{TITLE_MANY, TITLE_RUNS};
    case_map(TITLE_RUNS, TITLE_MANY, c)
}

/// `\xNN`, `\uNNNN` or `\UNNNNNNNN`, as `repr()` and `backslashreplace` write a
/// non-printable code point or lone surrogate.
pub fn escape_cp(cp: u32) -> String {
    if cp < 0x100 {
        format!("\\x{:02x}", cp)
    } else if cp < 0x10000 {
        format!("\\u{:04x}", cp)
    } else {
        format!("\\U{:08x}", cp)
    }
}

/// `repr(s)` for a sequence of Unicode code points (which may include lone surrogates).
pub fn repr_codepoints(s: &[u32]) -> String {
    let quote = if s.contains(&('\'' as u32)) && !s.contains(&('"' as u32)) {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for &cp in s {
        match cp {
            0x5C => out.push_str("\\\\"),
            0x09 => out.push_str("\\t"),
            0x0A => out.push_str("\\n"),
            0x0D => out.push_str("\\r"),
            _ if cp == quote as u32 => {
                out.push('\\');
                out.push(quote);
            }
            _ if (0x20..0x7F).contains(&cp) => out.push(cp as u8 as char),
            _ if is_printable_cp(cp) => {
                if let Some(c) = char::from_u32(cp) {
                    out.push(c);
                } else {
                    out.push_str(&escape_cp(cp));
                }
            }
            _ => out.push_str(&escape_cp(cp)),
        }
    }
    out.push(quote);
    out
}

/// Render code points as UTF-8, escaping any lone surrogates with `\udXXX`
/// (Python's `backslashreplace` error handler).
pub fn backslashreplace(s: &[u32]) -> String {
    let mut out = String::with_capacity(s.len());
    for &cp in s {
        match char::from_u32(cp) {
            Some(c) => out.push(c),
            None => out.push_str(&escape_cp(cp)),
        }
    }
    out
}

/// `str(UnicodeEncodeError)` for lone surrogates at `[start, end)` of `s`.
pub fn utf8_encode_error_message(s: &[u32], start: usize, end: usize) -> String {
    if end == start + 1 {
        format!(
            "'utf-8' codec can't encode character '{}' in position {}: surrogates not allowed",
            escape_cp(s[start]),
            start
        )
    } else {
        format!(
            "'utf-8' codec can't encode characters in position {}-{}: surrogates not allowed",
            start,
            end - 1
        )
    }
}

/// Error from CPython's UTF-8 decoder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Utf8DecodeError {
    pub start: usize,
    pub end: usize,
    pub reason: &'static str,
    pub byte: u8,
}

impl Utf8DecodeError {
    /// `str(UnicodeDecodeError)`.
    pub fn message(&self) -> String {
        if self.end == self.start + 1 {
            format!(
                "'utf-8' codec can't decode byte 0x{:02x} in position {}: {}",
                self.byte, self.start, self.reason
            )
        } else {
            format!(
                "'utf-8' codec can't decode bytes in position {}-{}: {}",
                self.start,
                self.end - 1,
                self.reason
            )
        }
    }
}

fn cont_byte(b: u8) -> bool {
    (0x80..=0xBF).contains(&b)
}

fn utf8_truncated(
    data: &[u8],
    at: usize,
    final_: bool,
    out: Vec<u32>,
) -> Result<(Vec<u32>, usize), Utf8DecodeError> {
    if final_ {
        Err(Utf8DecodeError {
            start: at,
            end: data.len(),
            reason: "unexpected end of data",
            byte: data[at],
        })
    } else {
        Ok((out, at))
    }
}

/// CPython's UTF-8 decoder returning code points and consumed byte count.
/// When `final_` is false, an incomplete trailing sequence stops cleanly and
/// returns the prefix decoded so far. When `surrogatepass` is true, encoded
/// surrogates (`0xED 0xA0..0xBF 0x80..0xBF`) decode to `0xD800..=0xDFFF`.
pub fn decode_utf8_codepoints(
    data: &[u8],
    final_: bool,
    surrogatepass: bool,
) -> Result<(Vec<u32>, usize), Utf8DecodeError> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    let n = data.len();
    let invalid = |start: usize, len: usize, reason: &'static str| Utf8DecodeError {
        start,
        end: start + len,
        reason,
        byte: data[start],
    };
    while i < n {
        let ch = data[i];
        if ch < 0x80 {
            out.push(ch as u32);
            i += 1;
            continue;
        }
        let left = n - i;
        if ch < 0xC2 {
            return Err(invalid(i, 1, "invalid start byte"));
        }
        if ch < 0xE0 {
            if left < 2 {
                return utf8_truncated(data, i, final_, out);
            }
            if !cont_byte(data[i + 1]) {
                return Err(invalid(i, 1, "invalid continuation byte"));
            }
            out.push(((ch as u32 & 0x1F) << 6) | (data[i + 1] as u32 & 0x3F));
            i += 2;
            continue;
        }
        if ch < 0xF0 {
            let bad_ed = |ch2: u8| !surrogatepass && ch == 0xED && ch2 >= 0xA0;
            if left < 3 {
                if left < 2 {
                    return utf8_truncated(data, i, final_, out);
                }
                let ch2 = data[i + 1];
                if !cont_byte(ch2) || (ch == 0xE0 && ch2 < 0xA0) || bad_ed(ch2) {
                    return Err(invalid(i, 1, "invalid continuation byte"));
                }
                return utf8_truncated(data, i, final_, out);
            }
            let (ch2, ch3) = (data[i + 1], data[i + 2]);
            if !cont_byte(ch2) || (ch == 0xE0 && ch2 < 0xA0) || bad_ed(ch2) {
                return Err(invalid(i, 1, "invalid continuation byte"));
            }
            if !cont_byte(ch3) {
                return Err(invalid(i, 2, "invalid continuation byte"));
            }
            out.push(((ch as u32 & 0x0F) << 12) | ((ch2 as u32 & 0x3F) << 6) | (ch3 as u32 & 0x3F));
            i += 3;
            continue;
        }
        if ch < 0xF5 {
            if left < 4 {
                if left < 2 {
                    return utf8_truncated(data, i, final_, out);
                }
                let ch2 = data[i + 1];
                if !cont_byte(ch2) || (if ch2 < 0x90 { ch == 0xF0 } else { ch == 0xF4 }) {
                    return Err(invalid(i, 1, "invalid continuation byte"));
                }
                if left < 3 {
                    return utf8_truncated(data, i, final_, out);
                }
                if !cont_byte(data[i + 2]) {
                    return Err(invalid(i, 2, "invalid continuation byte"));
                }
                return utf8_truncated(data, i, final_, out);
            }
            let (ch2, ch3, ch4) = (data[i + 1], data[i + 2], data[i + 3]);
            if !cont_byte(ch2) || (ch == 0xF0 && ch2 < 0x90) || (ch == 0xF4 && ch2 >= 0x90) {
                return Err(invalid(i, 1, "invalid continuation byte"));
            }
            if !cont_byte(ch3) {
                return Err(invalid(i, 2, "invalid continuation byte"));
            }
            if !cont_byte(ch4) {
                return Err(invalid(i, 3, "invalid continuation byte"));
            }
            out.push(
                ((ch as u32 & 0x07) << 18)
                    | ((ch2 as u32 & 0x3F) << 12)
                    | ((ch3 as u32 & 0x3F) << 6)
                    | (ch4 as u32 & 0x3F),
            );
            i += 4;
            continue;
        }
        return Err(invalid(i, 1, "invalid start byte"));
    }
    Ok((out, n))
}

/// CPython's UTF-8 decoder into a Rust `String`. With `surrogatepass`,
/// encoded surrogates become U+FFFD so a Rust `String` can hold them.
pub fn decode_utf8_py(data: &[u8], surrogatepass: bool) -> Result<String, Utf8DecodeError> {
    let (cps, _) = decode_utf8_codepoints(data, true, surrogatepass)?;
    Ok(cps
        .into_iter()
        .map(|cp| char::from_u32(cp).unwrap_or('\u{FFFD}'))
        .collect())
}

/// `repr(s)` for a str.
pub fn repr_str(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if !is_printable(c) => {
                let cp = c as u32;
                if cp < 0x100 {
                    out.push_str(&format!("\\x{:02x}", cp));
                } else if cp < 0x10000 {
                    out.push_str(&format!("\\u{:04x}", cp));
                } else {
                    out.push_str(&format!("\\U{:08x}", cp));
                }
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// `repr(x)` / `str(x)` for a float.
pub fn repr_float(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() {
            "-0.0".into()
        } else {
            "0.0".into()
        };
    }
    // Rust's {:e} is the shortest round-trip digits, as Python's repr is.
    let sci = format!("{:e}", x);
    let (mant, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let (neg, mant) = match mant.strip_prefix('-') {
        Some(m) => (true, m),
        None => (false, mant),
    };
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let decpt = exp + 1; // digits[0] sits just left of this decimal position
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if !(-4 < decpt && decpt <= 16) {
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if exp < 0 { '-' } else { '+' });
        out.push_str(&format!("{:02}", exp.abs()));
    } else if decpt <= 0 {
        out.push_str("0.");
        for _ in 0..(-decpt) {
            out.push('0');
        }
        out.push_str(&digits);
    } else {
        let d = decpt as usize;
        if digits.len() <= d {
            out.push_str(&digits);
            for _ in digits.len()..d {
                out.push('0');
            }
            out.push_str(".0");
        } else {
            out.push_str(&digits[..d]);
            out.push('.');
            out.push_str(&digits[d..]);
        }
    }
    out
}

/// Python's `round(x)` to an integer-valued float: ties go to even.
pub fn round_half_even(x: f64) -> f64 {
    let r = x.round(); // ties away from zero
    if (x - x.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        r - x.signum()
    } else {
        r
    }
}

/// `f"{x:.{prec}f}"`: fixed notation from the exact binary value, ties to
/// even, as Python's formatter (and Rust's) do.
pub fn format_fixed(x: f64, prec: usize) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    format!("{:.*}", prec, x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits() {
        assert_eq!(decimal_value('7'), Some(7));
        assert_eq!(decimal_value('\u{0663}'), Some(3));
        assert_eq!(decimal_value('a'), None);
        assert_eq!(decimal_value('\u{00B2}'), None); // superscript two is No
    }

    #[test]
    fn spaces_and_lines() {
        assert!(is_space('\u{1c}'));
        assert!(!is_space('\u{200b}'));
        assert_eq!(strip("\u{3000} x \n"), "x");
        assert_eq!(
            splitlines_keepends("a\r\nb\rc\u{2028}d"),
            vec!["a\r\n", "b\r", "c\u{2028}", "d"]
        );
        assert_eq!(first_line("Revert \"x\"\r\nbody"), "Revert \"x\"");
    }

    #[test]
    fn reprs() {
        assert_eq!(repr_str("it's"), "\"it's\"");
        assert_eq!(repr_str("a\nb"), "'a\\nb'");
        assert_eq!(repr_str("'\""), "'\\'\"'");
        assert_eq!(repr_float(1e16), "1e+16");
        assert_eq!(repr_float(1e15), "1000000000000000.0");
        assert_eq!(repr_float(1.5e-5), "1.5e-05");
        assert_eq!(repr_float(0.0001), "0.0001");
        assert_eq!(repr_float(2.5), "2.5");
        assert_eq!(repr_float(-3.0), "-3.0");
    }

    #[test]
    fn rounding() {
        assert_eq!(round_half_even(0.5), 0.0);
        assert_eq!(round_half_even(1.5), 2.0);
        assert_eq!(round_half_even(2.5), 2.0);
        assert_eq!(round_half_even(-0.5), 0.0);
        assert_eq!(round_half_even(2.6), 3.0);
        assert_eq!(format_fixed(0.25, 1), "0.2");
        assert_eq!(format_fixed(0.35, 1), "0.3"); // 0.35 is below .35 in binary
        assert_eq!(format_fixed(10.0, 1), "10.0");
    }

    #[test]
    fn exhaustive_unicode_classification_and_repr() {
        for cp in 0u32..=0x10FFFF {
            let Some(c) = char::from_u32(cp) else {
                continue;
            };
            let expect_space = in_ranges(crate::unicode_tables::SPACE, cp);
            assert_eq!(is_space(c), expect_space, "is_space {cp:#x}");

            let dec_idx = crate::unicode_tables::DECIMAL.partition_point(|&(lo, _)| lo <= cp);
            let expect_dec = if dec_idx > 0 && cp <= crate::unicode_tables::DECIMAL[dec_idx - 1].1 {
                Some((cp - crate::unicode_tables::DECIMAL[dec_idx - 1].0) % 10)
            } else {
                None
            };
            assert_eq!(decimal_value(c), expect_dec, "decimal_value {cp:#x}");

            let p = format!(" {c}x{c} ");
            let expect_strip = if expect_space {
                "x"
            } else {
                p.trim_matches(' ')
            };
            assert_eq!(strip(&p), expect_strip, "strip {cp:#x}");

            let s = c.to_string();
            let expect_repr = match c {
                '\\' => "'\\\\'".to_string(),
                '\t' => "'\\t'".to_string(),
                '\n' => "'\\n'".to_string(),
                '\r' => "'\\r'".to_string(),
                '\'' => "\"'\"".to_string(),
                _ if in_ranges(crate::unicode_tables::PRINTABLE, cp) => format!("'{c}'"),
                _ if cp < 0x100 => format!("'\\x{:02x}'", cp),
                _ if cp < 0x10000 => format!("'\\u{:04x}'", cp),
                _ => format!("'\\U{:08x}'", cp),
            };
            assert_eq!(repr_str(&s), expect_repr, "repr_str {cp:#x}");
        }
        // Unassigned characters like U+0378 must be escaped as Python does.
        assert_eq!(repr_str("\u{0378}"), "'\\u0378'");
    }

    /// FNV-1a 64 over little-endian u32s, as gen_unicode_tables.py hashes.
    struct Fnv(u64);

    impl Fnv {
        fn word(&mut self, w: u32) {
            for b in w.to_le_bytes() {
                self.0 = (self.0 ^ b as u64).wrapping_mul(0x100000001B3);
            }
        }
    }

    fn fingerprint(name: &str) -> u64 {
        let found = crate::unicode_tables::FINGERPRINTS
            .iter()
            .find(|&&(n, _)| n == name);
        found
            .unwrap_or_else(|| panic!("no fingerprint for {name}"))
            .1
    }

    /// Every compacted table, read through the lookups the tools use, gives
    /// Python 3.12's answer for every code point 0..=0x10FFFF: the hashes were
    /// taken from Python's str methods, not from the tables.
    #[test]
    fn every_table_matches_python_for_every_code_point() {
        use crate::unicode_tables as t;
        let properties: [(&str, &[(u32, u32)]); 12] = [
            ("SPACE", t::SPACE),
            ("DECIMAL", t::DECIMAL),
            ("DIGIT", t::DIGIT),
            ("WORD", t::WORD),
            ("PRINTABLE", t::PRINTABLE),
            ("CASE_IGNORABLE", t::CASE_IGNORABLE),
            ("LETTER", t::LETTER),
            ("UPPER", t::UPPER),
            ("LOWER", t::LOWER),
            ("CASED", t::CASED),
            ("XID_START", t::XID_START),
            ("XID_CONTINUE", t::XID_CONTINUE),
        ];
        for (name, table) in properties {
            assert!(table.windows(2).all(|w| w[0].1 < w[1].0), "{name} unsorted");
            let mut h = Fnv(0xCBF29CE484222325);
            for cp in (0u32..=0x10FFFF).filter(|&cp| in_ranges(table, cp)) {
                h.word(cp);
            }
            assert_eq!(h.0, fingerprint(name), "{name} differs from Python 3.12");
        }
        let maps: [(&str, fn(char) -> CaseMapped); 3] = [
            ("LOWER_MAP", lower_full),
            ("UPPER_MAP", upper_full),
            ("TITLE_MAP", title_full),
        ];
        for (name, map) in maps {
            let mut h = Fnv(0xCBF29CE484222325);
            for c in (0u32..=0x10FFFF).filter_map(char::from_u32) {
                let mapped = map(c);
                if mapped != CaseMapped::One(c) {
                    h.word(c as u32);
                    mapped.to_string().chars().for_each(|m| h.word(m as u32));
                    h.word(0xFFFF_FFFF);
                }
            }
            assert_eq!(h.0, fingerprint(name), "{name} differs from Python 3.12");
        }
        for runs in [t::LOWER_RUNS, t::UPPER_RUNS, t::TITLE_RUNS] {
            assert!(runs.windows(2).all(|w| w[0].1 < w[1].0), "overlapping runs");
        }
        // Spot checks a reader can verify by eye.
        assert_eq!(upper_full('\u{DF}'), CaseMapped::Many("SS"));
        assert_eq!(lower_full('\u{130}'), CaseMapped::Many("i\u{307}"));
        assert_eq!(title_full('\u{1C6}'), CaseMapped::One('\u{1C5}'));
        assert_eq!(upper_full('\u{101}'), CaseMapped::One('\u{100}'));
        assert_eq!(upper_full('\u{100}'), CaseMapped::One('\u{100}'));
        assert_eq!(lower_full('Z'), CaseMapped::One('z'));
    }

    /// The printable table is Python's own (`str.isprintable()`), not an
    /// approximation: these code points are not printable, so `repr()` escapes
    /// them exactly as Python 3 does. Checked with `repr(chr(cp))` in Python 3.15.
    #[test]
    fn printable_table_matches_python_repr() {
        for cp in [0x0378u32, 0x2028, 0xE0001, 0xF0000, 0x10FFFE] {
            let c = char::from_u32(cp).expect("valid scalar");
            assert!(!is_printable(c), "U+{cp:04X} must not be printable");
        }
        // Control: a printable non-ASCII letter must stay as it is.
        assert!(is_printable('\u{e9}'));
        assert_eq!(repr_str("\u{e9}"), "'\u{e9}'");
        assert_eq!(repr_str("\u{0378}"), "'\\u0378'");
        assert_eq!(repr_str("\u{2028}"), "'\\u2028'");
        assert_eq!(repr_str("\u{e0001}"), "'\\U000e0001'");
        assert_eq!(repr_str("\u{f0000}"), "'\\U000f0000'");
        assert_eq!(repr_str("\u{10fffe}"), "'\\U0010fffe'");
    }

    #[test]
    fn extended_pystr_helpers_match_cpython() {
        assert!(is_space_cp(0x3000));
        assert!(!is_space_cp(0x200B));
        assert!(is_word('_'));
        assert!(!is_word('-'));
        assert!(is_word_cp(0x41));
        assert!(is_digit('\u{00B2}'));
        assert!(!is_decimal('\u{00B2}'));
        assert!(is_decimal('\u{0663}'));
        assert_eq!(decimal_cp(0x0663), Some(3));
        assert_eq!(lstrip(" \u{3000}x "), "x ");
        assert_eq!(rstrip(" x\u{3000} "), " x");
        assert!(is_line_break('\u{2028}'));
        assert!(!is_line_break(' '));
        assert_eq!(splitlines("a\nb\r\nc", false), vec!["a", "b", "c"]);
        assert_eq!(splitlines_slices("a\nb\r\nc\n"), vec!["a", "b", "c"]);
        assert_eq!(splitlines_slices(""), Vec::<&str>::new());

        assert_eq!(escape_cp(0x7F), "\\x7f");
        assert_eq!(escape_cp(0x200B), "\\u200b");
        assert_eq!(escape_cp(0xE0001), "\\U000e0001");
        assert_eq!(repr_codepoints(&[0x61, 0xD800, 0x27]), "\"a\\ud800'\"");
        assert_eq!(backslashreplace(&[0x61, 0xD800, 0xE9]), "a\\ud800é");
        assert_eq!(
            utf8_encode_error_message(&[0xD800], 0, 1),
            "'utf-8' codec can't encode character '\\ud800' in position 0: surrogates not allowed"
        );
        assert_eq!(
            utf8_encode_error_message(&[0x61, 0xD800, 0xDFFF], 1, 3),
            "'utf-8' codec can't encode characters in position 1-2: surrogates not allowed"
        );
    }

    #[test]
    fn decode_utf8_matches_cpython() {
        assert_eq!(decode_utf8_py(b"ok\xc3\xa9", false).unwrap(), "ok\u{e9}");
        assert_eq!(
            decode_utf8_py(b"a\xffb", false).unwrap_err().message(),
            "'utf-8' codec can't decode byte 0xff in position 1: invalid start byte"
        );
        assert_eq!(
            decode_utf8_py(b"\xe2\x82", false).unwrap_err().message(),
            "'utf-8' codec can't decode bytes in position 0-1: unexpected end of data"
        );
        assert_eq!(
            decode_utf8_py(b"\xf0\x90\x28", false)
                .unwrap_err()
                .message(),
            "'utf-8' codec can't decode bytes in position 0-1: invalid continuation byte"
        );
        assert_eq!(
            decode_utf8_py(b"\xe0\x80\x80", false)
                .unwrap_err()
                .message(),
            "'utf-8' codec can't decode byte 0xe0 in position 0: invalid continuation byte"
        );
        assert!(decode_utf8_py(b"\xed\xa0\x80", false).is_err());
        assert_eq!(
            decode_utf8_codepoints(b"\xed\xa0\x80", true, true).unwrap(),
            (vec![0xD800], 3)
        );
        assert_eq!(decode_utf8_py(b"\xed\xa0\x80", true).unwrap(), "\u{FFFD}");
        assert_eq!(
            decode_utf8_codepoints(b"a\xe2\x82", false, false).unwrap(),
            (vec![0x61], 1)
        );
    }
}
