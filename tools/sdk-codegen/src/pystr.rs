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

//! Python's `str` where Rust's differs: lengths in code points, what counts as
//! upper case, a digit or whitespace, how `upper`, `lower` and `capitalize`
//! map, and how `repr` quotes. The facts come from Python 3.12 itself, by
//! way of src/unicode_tables.rs.

use crate::unicode_tables as t;
pub use vitruvian_pycompat::pystr::{
    is_decimal, is_digit, is_line_break, is_printable, is_space, is_word, repr_float, repr_str,
    rstrip, splitlines, strip,
};

fn in_ranges(table: &[(u32, u32)], c: char) -> bool {
    vitruvian_pycompat::pystr::in_ranges(table, c as u32)
}

fn mapped(table: &'static [(u32, &'static str)], c: char) -> Option<&'static str> {
    let cp = c as u32;
    table
        .binary_search_by_key(&cp, |&(k, _)| k)
        .ok()
        .map(|i| table[i].1)
}

/// `str.isalpha()` of one character.
pub fn is_alpha(c: char) -> bool {
    in_ranges(t::ALPHA, c)
}

/// `str.isupper()` of one character.
pub fn is_upper(c: char) -> bool {
    in_ranges(t::UPPER, c)
}

/// `str.islower()` of one character.
pub fn is_lower(c: char) -> bool {
    in_ranges(t::LOWER, c)
}

/// `str.isidentifier()`.
pub fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        None => false,
        Some(first) => in_ranges(t::ID_START, first) && chars.all(|c| in_ranges(t::ID_CONTINUE, c)),
    }
}

/// `c.upper()` for one character.
pub fn upper_char(c: char) -> String {
    match mapped(t::UPPER_MAP, c) {
        Some(m) => m.to_string(),
        None => c.to_string(),
    }
}

/// `c.lower()` for one character, which no final sigma touches.
pub fn lower_char(c: char) -> String {
    match mapped(t::LOWER_MAP, c) {
        Some(m) => m.to_string(),
        None => c.to_string(),
    }
}

/// `s.upper()`.
pub fn upper(s: &str) -> String {
    s.chars().map(upper_char).collect()
}

/// `s.lower()` with the final sigma rule, as CPython's lower_ucs4 does it.
pub fn lower(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        out.push_str(&lower_at(&chars, i, c));
    }
    out
}

fn lower_at(chars: &[char], i: usize, c: char) -> String {
    if c == '\u{3a3}' {
        return if final_sigma(chars, i) {
            "\u{3c2}".into()
        } else {
            "\u{3c3}".into()
        };
    }
    lower_char(c)
}

fn final_sigma(chars: &[char], i: usize) -> bool {
    let mut j = i as isize - 1;
    while j >= 0 && in_ranges(t::CASE_IGNORABLE, chars[j as usize]) {
        j -= 1;
    }
    let before = j >= 0 && in_ranges(t::CASED, chars[j as usize]);
    if !before {
        return false;
    }
    let mut k = i + 1;
    while k < chars.len() && in_ranges(t::CASE_IGNORABLE, chars[k]) {
        k += 1;
    }
    k == chars.len() || !in_ranges(t::CASED, chars[k])
}

/// `s.capitalize()`: the first character in title case, the rest lower.
pub fn capitalize(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if i == 0 {
            match mapped(t::TITLE_MAP, c) {
                Some(m) => out.push_str(m),
                None => out.push(c),
            }
        } else {
            out.push_str(&lower_at(&chars, i, c));
        }
    }
    out
}

/// `len(s)`.
pub fn len(s: &str) -> usize {
    s.chars().count()
}

/// `s[a:b]` on code points, clamped as a slice is.
pub fn slice(s: &str, a: usize, b: usize) -> String {
    s.chars().skip(a).take(b.saturating_sub(a)).collect()
}

/// `s.ljust(width)`.
pub fn ljust(s: &str, width: usize) -> String {
    let n = len(s);
    let mut out = s.to_string();
    for _ in n..width {
        out.push(' ');
    }
    out
}

/// `s.expandtabs(tabsize)`.
pub fn expandtabs(s: &str, tabsize: usize) -> String {
    let mut out = String::new();
    let mut col = 0usize;
    for c in s.chars() {
        match c {
            '\t' => {
                if tabsize > 0 {
                    let n = tabsize - col % tabsize;
                    for _ in 0..n {
                        out.push(' ');
                    }
                    col += n;
                }
            }
            '\n' | '\r' => {
                out.push(c);
                col = 0;
            }
            c => {
                out.push(c);
                col += 1;
            }
        }
    }
    out
}

/// Python 3.12's keywords (`keyword.iskeyword`).
pub fn is_keyword(s: &str) -> bool {
    matches!(
        s,
        "False"
            | "None"
            | "True"
            | "and"
            | "as"
            | "assert"
            | "async"
            | "await"
            | "break"
            | "class"
            | "continue"
            | "def"
            | "del"
            | "elif"
            | "else"
            | "except"
            | "finally"
            | "for"
            | "from"
            | "global"
            | "if"
            | "import"
            | "in"
            | "is"
            | "lambda"
            | "nonlocal"
            | "not"
            | "or"
            | "pass"
            | "raise"
            | "return"
            | "try"
            | "while"
            | "with"
            | "yield"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cases() {
        assert!(is_upper('A'));
        assert!(!is_upper('a'));
        assert!(!is_upper('1'));
        assert!(is_lower('\u{df}'));
        assert_eq!(upper("stra\u{df}e"), "STRASSE");
        assert_eq!(lower_char('\u{130}'), "i\u{307}");
        assert_eq!(lower("A\u{3a3}"), "a\u{3c2}");
        assert_eq!(lower("\u{3a3}"), "\u{3c3}");
        assert_eq!(lower("A\u{3a3}B"), "a\u{3c3}b");
        assert_eq!(capitalize("nOTIFY"), "Notify");
        assert_eq!(capitalize("\u{1c6}x"), "\u{1c5}x");
        assert_eq!(capitalize(""), "");
    }

    #[test]
    fn classes() {
        assert!(is_digit('\u{b2}'));
        assert!(!is_decimal('\u{b2}'));
        assert!(is_decimal('\u{663}'));
        assert!(is_word('_'));
        assert!(!is_word('-'));
        assert!(is_space('\u{a0}'));
        assert!(!is_space('\u{200b}'));
        assert!(is_identifier("_a1"));
        assert!(!is_identifier("1a"));
        assert!(!is_identifier(""));
        assert!(is_keyword("lambda"));
        assert!(!is_keyword("match"));
    }

    #[test]
    fn strings() {
        assert_eq!(len("h\u{e9}"), 2);
        assert_eq!(slice("hello", 1, 3), "el");
        assert_eq!(slice("hi", 1, 9), "i");
        assert_eq!(ljust("ab", 4), "ab  ");
        assert_eq!(strip("\u{3000} x \n"), "x");
        assert_eq!(expandtabs("a\tb", 8), "a       b");
        assert_eq!(expandtabs("\t", 8), "        ");
        assert_eq!(
            splitlines("a\r\nb\rc\u{2028}d", true),
            vec!["a\r\n", "b\r", "c\u{2028}", "d"]
        );
        assert_eq!(splitlines("a\nb\n", false), vec!["a", "b"]);
    }

    #[test]
    fn reprs() {
        assert_eq!(repr_str("it's"), "\"it's\"");
        assert_eq!(repr_str("a\nb"), "'a\\nb'");
        assert_eq!(repr_str("'\""), "'\\'\"'");
        assert_eq!(repr_str("\u{7f}\u{a0}\u{e9}"), "'\\x7f\\xa0\u{e9}'");
        assert_eq!(repr_str("\u{200b}"), "'\\u200b'");
        assert_eq!(repr_float(1e16), "1e+16");
        assert_eq!(repr_float(1e15), "1000000000000000.0");
        assert_eq!(repr_float(1.5e-5), "1.5e-05");
        assert_eq!(repr_float(0.0001), "0.0001");
        assert_eq!(repr_float(-3.0), "-3.0");
        assert_eq!(repr_float(f64::INFINITY), "inf");
    }
}
