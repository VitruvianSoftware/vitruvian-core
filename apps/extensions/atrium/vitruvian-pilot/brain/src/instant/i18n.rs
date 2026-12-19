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

//! Instant commands in other languages (Pilot's own, from OpenSky): "scroll
//! down", "scroll up" and "open the calculator" in 67 languages, from
//! OpenSky's `app/phrases.json` (MIT, Copyright (c) 2026 Saad Kamal and
//! Opensky contributors; see THIRD_PARTY_NOTICES.md), become the English
//! phrase Freefall's instant commands already know. Anything else goes on
//! as typed.

use std::collections::BTreeMap;
use std::sync::OnceLock;

/// OpenSky's phrases (only the commands), by language then command.
const PHRASES: &str = include_str!("opensky_phrases.json");

/// What each command is in English, as Freefall's instant commands read it.
const ENGLISH: &[(&str, &str)] = &[
    ("down", "scroll down"),
    ("up", "scroll up"),
    ("calculator", "open Calculator"),
];

/// A phrase as compared: lower case, sentence punctuation and extra spaces
/// gone (Unicode-aware; Chinese and Japanese have no spaces to lose).
fn key(s: &str) -> String {
    s.trim()
        .trim_end_matches(['.', '!', '。', '！', '؟', '?', '।'])
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn table() -> &'static BTreeMap<String, &'static str> {
    static T: OnceLock<BTreeMap<String, &'static str>> = OnceLock::new();
    T.get_or_init(|| {
        let langs: BTreeMap<String, BTreeMap<String, Vec<String>>> =
            serde_json::from_str(PHRASES).expect("the phrases are valid JSON");
        let mut t = BTreeMap::new();
        for commands in langs.values() {
            for (command, english) in ENGLISH {
                for phrase in commands.get(*command).into_iter().flatten() {
                    t.entry(key(phrase)).or_insert(*english);
                }
            }
        }
        t
    })
}

/// The English instant command `text` says in another language, or None.
pub fn to_english(text: &str) -> Option<&'static str> {
    table().get(&key(text)).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opensky_examples_scroll_in_four_languages() {
        // OpenSky's README examples, all "scroll down".
        for phrase in [
            "Desplázate hacia abajo",
            "مرر للأسفل",
            "Sogeza chini",
            "向下滚动",
        ] {
            assert_eq!(to_english(phrase), Some("scroll down"), "{phrase}");
        }
        assert_eq!(to_english("  desplázate HACIA arriba. "), Some("scroll up"));
        assert_eq!(to_english("Abre la calculadora"), Some("open Calculator"));
        assert_eq!(to_english("打开计算器"), Some("open Calculator"));
        assert_eq!(
            to_english("Scroll down"),
            Some("scroll down"),
            "English too"
        );
        assert_eq!(
            to_english("Abre el navegador"),
            None,
            "the default browser is not named here"
        );
        assert_eq!(to_english("escribe un correo"), None);
        assert!(table().len() > 150, "{}", table().len());
    }

    #[test]
    fn every_language_has_both_scrolls() {
        let langs: BTreeMap<String, BTreeMap<String, Vec<String>>> =
            serde_json::from_str(PHRASES).unwrap();
        assert_eq!(langs.len(), 67);
        for (lang, c) in &langs {
            for cmd in ["down", "up"] {
                assert!(c.get(cmd).is_some_and(|p| !p.is_empty()), "{lang} {cmd}");
            }
        }
    }
}
