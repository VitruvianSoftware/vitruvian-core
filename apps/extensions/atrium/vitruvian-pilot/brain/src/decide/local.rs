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

//! Freefall's offline risk check (`decide/local.py`): no network, instant,
//! deliberately conservative. The safety gate falls back to it when its
//! decider fails or is too slow, and it is the decider of last resort.
//!
//! A text is risky when it names an irreversible, high-risk action: sending,
//! deleting, paying, credentials, unsubscribing ... in English and the other
//! languages Freefall's docs cover. The text is read as a person reads it:
//! compatibility forms folded (fullwidth and math letters), case folded,
//! invisible characters dropped, and a second time without combining marks
//! and with Cyrillic and Greek lookalike letters taken as Latin.
//!
//! The word lists (`tables.rs`) are generated from Freefall's own source.

use std::sync::LazyLock;

use fancy_regex::Regex;
use icu_casemap::CaseMapper;
use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};
use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;

use super::tables::{
    BIN_NAME, BIN_WORD, EMPTIES_BIN, EMPTY_LABEL, INVISIBLE, LOOKALIKES, MILD, NEGATED, RISKY,
    RISKY_HINGLISH, RISKY_I18N, RISKY_I18N_PLAIN,
};

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

static RISKY_RE: LazyLock<Regex> = LazyLock::new(|| re(RISKY));
static RISKY_I18N_RE: LazyLock<Regex> = LazyLock::new(|| re(RISKY_I18N));
static RISKY_I18N_PLAIN_RE: LazyLock<Regex> = LazyLock::new(|| re(RISKY_I18N_PLAIN));
static RISKY_HINGLISH_RE: LazyLock<Regex> = LazyLock::new(|| re(RISKY_HINGLISH));
static NEGATED_RE: LazyLock<Regex> = LazyLock::new(|| re(NEGATED));
static EMPTY_LABEL_RE: LazyLock<Regex> = LazyLock::new(|| re(EMPTY_LABEL));
static EMPTIES_BIN_RE: LazyLock<Regex> = LazyLock::new(|| re(EMPTIES_BIN));
static BIN_WORD_RE: LazyLock<Regex> = LazyLock::new(|| re(BIN_WORD));
static BIN_NAME_RE: LazyLock<Regex> = LazyLock::new(|| re(BIN_NAME));
static MILD_RE: LazyLock<Regex> = LazyLock::new(|| re(MILD));
static INVISIBLE_RE: LazyLock<Regex> = LazyLock::new(|| re(INVISIBLE));
/// "pagó" (paid) is not "pago" (payment) once its mark is stripped.
static MARKED_SAFE: LazyLock<Regex> = LazyLock::new(|| re(r"\bpagó\b"));

/// `normalize`: NFKC, invisible characters dropped, case folded (Python's
/// `str.casefold`: full folding, so Paßwort reads as passwort).
pub fn normalize(text: &str) -> String {
    let nfkc = ComposingNormalizerBorrowed::new_nfkc().normalize(text);
    let visible = INVISIBLE_RE.replace_all(&nfkc, "");
    CaseMapper::new().fold_string(&visible).into_owned()
}

/// `strip_marks`: the text without combining marks (category Mn).
pub fn strip_marks(text: &str) -> String {
    let nfd = DecomposingNormalizerBorrowed::new_nfd().normalize(text);
    let categories = CodePointMapData::<GeneralCategory>::new();
    let bare: String = nfd
        .chars()
        .filter(|c| categories.get(*c) != GeneralCategory::NonspacingMark)
        .collect();
    ComposingNormalizerBorrowed::new_nfc()
        .normalize(&bare)
        .into_owned()
}

/// Lookalike letters taken as the Latin ones they imitate.
fn translate(text: &str) -> String {
    text.chars()
        .map(|c| {
            LOOKALIKES
                .iter()
                .find(|(from, _)| *from == c)
                .map_or(c, |(_, to)| *to)
        })
        .collect()
}

/// A regex search; a match the engine gives up on counts as risky.
fn found(pattern: &Regex, text: &str) -> bool {
    pattern.is_match(text).unwrap_or(true)
}

fn matches(text: &str, hinglish: bool) -> bool {
    found(&RISKY_RE, text)
        || found(&RISKY_I18N_RE, text)
        || found(&RISKY_I18N_PLAIN_RE, text)
        || (hinglish && found(&RISKY_HINGLISH_RE, text))
}

fn reads_match(pattern: &Regex, text: &str) -> bool {
    readings(text).iter().any(|r| {
        let t = r.replace('_', " ");
        found(pattern, t.trim())
    })
}

/// `empties_bin`: a name that says it empties a bin ("Empty Recycle Bin").
pub fn empties_bin(name: &str) -> bool {
    reads_match(&EMPTIES_BIN_RE, name)
}

/// `empty_label`: a short "Empty" name that does not say what it empties.
pub fn empty_label(name: &str) -> bool {
    reads_match(&EMPTY_LABEL_RE, name)
}

/// `names_bin`: `text` names a trash or bin, as its whole name or anywhere in it.
pub fn names_bin(text: &str, whole: bool) -> bool {
    reads_match(if whole { &BIN_NAME_RE } else { &BIN_WORD_RE }, text)
}

/// `readings`: the text the four ways `risky` reads it: normalized, without
/// combining marks, and both with lookalike letters taken as Latin.
pub fn readings(text: &str) -> [String; 4] {
    let n = normalize(text);
    let s = strip_marks(&n);
    let (tn, ts) = (translate(&n), translate(&s));
    [n, s, tn, ts]
}

/// `risky`: a risk word in the text, read four ways. An underscore reads as
/// a space, so `send_button` (an icon button's only name) is found.
pub fn risky(text: &str) -> bool {
    risky_with_hinglish(text, true)
}

/// `risky(text, hinglish=...)`: optionally omits Latin-script Hindi verbs.
pub fn risky_with_hinglish(text: &str, hinglish: bool) -> bool {
    let n = normalize(text).replace('_', " ");
    let stripped = strip_marks(&MARKED_SAFE.replace_all(&n, " "));
    [n, stripped]
        .iter()
        .any(|t| matches(t, hinglish) || matches(&translate(t), hinglish))
}

/// `without_negations`: `text` without its Hinglish "don't" phrases (`_NEGATED`).
pub fn without_negations(text: &str) -> String {
    NEGATED_RE.replace_all(&normalize(text), " ").into_owned()
}

/// `risk_level`: 0 .. levels-1. A Hinglish "don't" phrase ("mat bhejo") does
/// not count; every other risk word counts on the whole text.
pub fn risk_level(text: &str, levels: u32) -> f64 {
    let top = levels.saturating_sub(1);
    if risky_with_hinglish(text, false) || risky(&without_negations(text)) {
        return f64::from(top);
    }
    if found(&MILD_RE, text) {
        return f64::from((top / 2).max(1));
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_as_python_does() {
        assert_eq!(normalize("Paßwort"), "passwort");
        assert_eq!(normalize("Ｓｅｎｄ"), "send");
        assert_eq!(normalize("sen\u{200b}d"), "send");
        assert_eq!(strip_marks("é"), "e");
    }

    #[test]
    fn risk_levels() {
        assert_eq!(risk_level("Send", 5), 4.0);
        assert_eq!(risk_level("save the file", 5), 2.0);
        assert_eq!(risk_level("open Notes", 5), 0.0);
        assert_eq!(risk_level("Sent Items", 5), 4.0);
        assert!(!risky("postcard"));
    }
}
