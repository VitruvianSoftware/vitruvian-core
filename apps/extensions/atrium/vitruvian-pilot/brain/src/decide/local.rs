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

use super::tables::{INVISIBLE, LOOKALIKES, MILD, RISKY, RISKY_I18N, RISKY_I18N_PLAIN};

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

static RISKY_RE: LazyLock<Regex> = LazyLock::new(|| re(RISKY));
static RISKY_I18N_RE: LazyLock<Regex> = LazyLock::new(|| re(RISKY_I18N));
static RISKY_I18N_PLAIN_RE: LazyLock<Regex> = LazyLock::new(|| re(RISKY_I18N_PLAIN));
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

fn matches(text: &str) -> bool {
    found(&RISKY_RE, text) || found(&RISKY_I18N_RE, text) || found(&RISKY_I18N_PLAIN_RE, text)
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
    let n = normalize(text).replace('_', " ");
    let stripped = strip_marks(&MARKED_SAFE.replace_all(&n, " "));
    [n, stripped]
        .iter()
        .any(|t| matches(t) || matches(&translate(t)))
}

/// `risk_level`: 0 .. levels-1. Risky is the top level; a milder action
/// (save, download, install, share, close ...) the middle; anything else 0.
pub fn risk_level(text: &str, levels: u32) -> f64 {
    let top = levels.saturating_sub(1);
    if risky(text) {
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
