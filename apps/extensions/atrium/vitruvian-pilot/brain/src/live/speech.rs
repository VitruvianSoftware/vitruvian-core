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

//! Sound and speech for Live: the energy check, resampling, and the stop
//! words a whole utterance may be (Freefall's `live/base.py`,
//! `live/agent.py` `voiced` and `audio/utterance.py`).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use fancy_regex::Regex;
use icu_normalizer::DecomposingNormalizerBorrowed;
use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;

/// `voiced`: a cheap energy check on PCM16LE: the RMS of the first 100 ms
/// (every fourth sample) over full scale is above `threshold` (0.01).
pub fn voiced(pcm: &[u8]) -> bool {
    voiced_above(pcm, 0.01)
}

pub fn voiced_above(pcm: &[u8], threshold: f64) -> bool {
    let even = &pcm[..pcm.len() / 2 * 2];
    let head = &even[..even.len().min(4800)];
    let samples: Vec<i64> = head
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i64::from(i16::from_le_bytes([b[0], b[1]])))
        .collect();
    let every_fourth: Vec<i64> = samples.iter().step_by(4).copied().collect();
    if every_fourth.is_empty() {
        return false;
    }
    let mean = every_fourth.iter().map(|x| (x * x) as f64).sum::<f64>() / every_fourth.len() as f64;
    mean.sqrt() / 32768.0 > threshold
}

/// `resample_pcm16`: a linear resample of mono PCM16LE. Cheap and good
/// enough for speech.
pub fn resample_pcm16(pcm: &[u8], src: u32, dst: u32) -> Vec<u8> {
    if src == dst || pcm.is_empty() {
        return pcm.to_vec();
    }
    let a: Vec<i32> = pcm[..pcm.len() / 2 * 2]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i32::from(i16::from_le_bytes([b[0], b[1]])))
        .collect();
    let n = a.len();
    if n == 0 {
        return vec![];
    }
    let m = ((n as f64 * f64::from(dst) / f64::from(src)) as usize).max(1);
    let ratio = f64::from(src) / f64::from(dst);
    let mut out = Vec::with_capacity(m * 2);
    for i in 0..m {
        let x = i as f64 * ratio;
        let j = x as usize;
        let f = x - j as f64;
        let s0 = if j < n { a[j] } else { a[n - 1] };
        let s1 = if j + 1 < n { a[j + 1] } else { s0 };
        let v = (f64::from(s0) + f64::from(s1 - s0) * f) as i32;
        out.extend((v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16).to_le_bytes());
    }
    out
}

/// A recognizer writes what it did not hear as words in brackets: `[BLANK_AUDIO]`,
/// `[ Silence ]`, `(coughs)`, `(upbeat music)`, `*laughs*`, `♪ ... ♪`, and the
/// fullwidth brackets Japanese and Chinese engines use.
static TAGS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[[^\]]*\]|\([^)]*\)|（[^）]*）|［[^］]*］|【[^】]*】|\*[^*]*\*|[♪♫]+")
        .expect("a valid pattern")
});
/// The ASCII-only brackets the stop check removed before the fullwidth ones
/// were added to `TAGS`. A fullwidth group such as `（停止）` or `【停止】` is a
/// stop under this clean, and a stop must never be lost by a wider tag list.
static ASCII_TAGS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[[^\]]*\]|\([^)]*\)|\*[^*]*\*|[♪♫]+").expect("a valid pattern"));

/// The words noise annotations are made of (`_TAG_WORDS`).
const TAG_WORDS: &[&str] = &[
    "blank",
    "audio",
    "silence",
    "silent",
    "pause",
    "noise",
    "noises",
    "music",
    "laughs",
    "laughing",
    "laughter",
    "cough",
    "coughs",
    "coughing",
    "sigh",
    "sighs",
    "sighing",
    "applause",
    "clapping",
    "claps",
    "beep",
    "beeps",
    "static",
    "gunshot",
    "gunshots",
    "rustling",
    "shuffling",
    "unintelligible",
    "inaudible",
    "indistinct",
    "mumbling",
    "humming",
    "singing",
    "breathing",
    "typing",
    "ringing",
    "barking",
    // the fullwidth forms (the same tags in Japanese and Chinese engines)
    "音楽",
    "雑音",
    "拍手",
    "無音",
    "咳",
    "笑い",
];

/// A word, and `BLANK_AUDIO` as two (`_WORD`).
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\W_]+").expect("a valid pattern"));

fn category(c: char) -> GeneralCategory {
    CodePointMapData::<GeneralCategory>::new().get(c)
}

fn is_letter_or_number(c: char) -> bool {
    matches!(
        category(c),
        GeneralCategory::UppercaseLetter
            | GeneralCategory::LowercaseLetter
            | GeneralCategory::TitlecaseLetter
            | GeneralCategory::ModifierLetter
            | GeneralCategory::OtherLetter
            | GeneralCategory::DecimalNumber
            | GeneralCategory::LetterNumber
            | GeneralCategory::OtherNumber
    )
}

fn is_punctuation(c: char) -> bool {
    matches!(
        category(c),
        GeneralCategory::ConnectorPunctuation
            | GeneralCategory::DashPunctuation
            | GeneralCategory::OpenPunctuation
            | GeneralCategory::ClosePunctuation
            | GeneralCategory::InitialPunctuation
            | GeneralCategory::FinalPunctuation
            | GeneralCategory::OtherPunctuation
    )
}

fn is_digit(c: char) -> bool {
    c.is_ascii_digit() || category(c) == GeneralCategory::DecimalNumber
}

/// `_drop_tag`: what a bracketed group becomes: `" "` when it is an
/// annotation, else itself.
fn drop_tag(text: &str) -> &str {
    let words: Vec<&str> = WORD.find_iter(text).flatten().map(|m| m.as_str()).collect();
    if words.is_empty() {
        return " ";
    }
    if text.chars().any(is_digit) {
        return text;
    }
    if words
        .iter()
        .any(|w| TAG_WORDS.contains(&freefall_pycompat::text::lower(w).as_str()))
    {
        " "
    } else {
        text
    }
}

/// `clean_transcript`: the spoken words only; "" when the transcript holds
/// nothing but the noise tags speech-to-text writes.
///
/// Whether there is speech at all is decided with every bracketed group
/// removed, as before: "(chuckles)", "[SOUND]" or "(2)" alone is not a
/// request, whatever the group says. Only when there are spoken words outside
/// the groups are the dictated groups kept beside them ("translate (hello)").
pub fn clean_transcript(text: &str) -> String {
    if !TAGS
        .replace_all(text, " ")
        .chars()
        .any(is_letter_or_number)
    {
        return String::new();
    }
    let replaced = TAGS.replace_all(text, |caps: &fancy_regex::Captures<'_, str>| {
        drop_tag(&caps[0]).to_string()
    });
    replaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn ascii_clean(text: &str) -> String {
    let words = ASCII_TAGS.replace_all(text, " ");
    if !words.chars().any(is_letter_or_number) {
        return String::new();
    }
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `_norm`: lower case, no punctuation but ' and -, no combining marks,
/// single spaces.
pub(crate) fn norm(text: &str) -> String {
    let lowered = freefall_pycompat::text::lower(&text.replace('’', "'"));
    let nfd = DecomposingNormalizerBorrowed::new_nfd().normalize(&lowered);
    let s: String = nfd
        .chars()
        .filter(|c| category(*c) != GeneralCategory::NonspacingMark)
        .map(|c| {
            if is_punctuation(c) && c != '\'' && c != '-' {
                ' '
            } else {
                c
            }
        })
        .collect();
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches([' ', '\'', '-'])
        .to_string()
}

/// A whole utterance that means stop (`_STOP_WORDS`).
const STOP_WORDS: &[&str] = &[
    // English
    "stop",
    "stop it",
    "stop now",
    "stop that",
    "stop stop",
    "cancel",
    "cancel that",
    "cancel it",
    "abort",
    "halt",
    "never mind",
    "nevermind",
    "freeze",
    // French
    "arrête",
    "arrete",
    "arrêtez",
    "arretez",
    "arrête-toi",
    "arrête toi",
    "arrête ça",
    "stoppe",
    "annule",
    "annuler",
    // Spanish, Portuguese
    "para",
    "pare",
    "detente",
    "alto",
    "cancela",
    "basta",
    "parar",
    // German
    "stopp",
    "abbrechen",
    "aufhören",
    "hör auf",
    // Arabic (with and without the article and hamza forms)
    "توقف",
    "وقف",
    "قف",
    "أوقف",
    "اوقف",
    "كفى",
    "إلغاء",
    "الغاء",
    "ألغ",
    "الغ",
    // Hindi, Chinese, Japanese, Korean, Russian
    "रुको",
    "बंद करो",
    "रुक जाओ",
    "停",
    "停止",
    "停下",
    "别动",
    "取消",
    "止めて",
    "やめて",
    "ストップ",
    "止まれ",
    "멈춰",
    "그만",
    "정지",
    "стоп",
    "остановись",
    "хватит",
    "отмена",
];

static STOPS: LazyLock<BTreeSet<String>> =
    LazyLock::new(|| STOP_WORDS.iter().map(|w| norm(w)).collect());

pub(crate) fn stop_words() -> &'static BTreeSet<String> {
    &STOPS
}

/// Polite words around a stop ("hey pilot, stop please"): Freefall's, with
/// the assistant's name as the person says it here.
const POLITE: &str =
    r"hey|ok|okay|please|freefall|vitruvian pilot|pilot|s'il te plait|por favor|bitte|من فضلك";

static LEAD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"^(?:(?:{POLITE})\s+)+")).expect("a valid pattern"));
static TRAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"(?:\s+(?:{POLITE}))+$")).expect("a valid pattern"));

fn is_stop_words(cleaned: &str) -> bool {
    let s = norm(cleaned);
    let s = LEAD.replace(&s, "");
    let s = TRAIL.replace(&s, "");
    let s = s.trim();
    if STOPS.contains(s) {
        return true;
    }
    // "stop, stop" / "arrête arrête"
    let parts: Vec<&str> = s.split_whitespace().collect();
    matches!(parts.len(), 2 | 3) && parts.iter().all(|p| *p == parts[0]) && STOPS.contains(parts[0])
}

/// `is_stop`: the whole utterance is a stop word ("stop", "arrête",
/// "توقف"...), so "stop the timer" stays a request.
pub fn is_stop(text: &str) -> bool {
    // Every bracketed group is removed before matching, dictated or not:
    // "(clears throat) Stop." and "stop (2)" are a stop, and a running task
    // must not go on acting after the person said it. The text is also checked
    // with only ASCII brackets removed, so a fullwidth "（停止）" still stops.
    is_stop_words(&TAGS.replace_all(&clean_transcript(text), " "))
        || is_stop_words(&ascii_clean(text))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn tone(seconds: f64, amp: f64, rate: u32) -> Vec<u8> {
        (0..(seconds * f64::from(rate)) as usize)
            .flat_map(|i| {
                let v = amp
                    * 32767.0
                    * (2.0 * std::f64::consts::PI * 220.0 * i as f64 / f64::from(rate)).sin();
                (v as i16).to_le_bytes()
            })
            .collect()
    }

    #[test]
    fn voiced_and_resample() {
        assert!(voiced(&tone(0.04, 0.3, 24_000)));
        assert!(!voiced(&vec![0u8; 960 * 2]));
        assert!(!voiced(&[]));
        let out = resample_pcm16(&tone(0.1, 0.3, 24_000), 24_000, 16_000);
        assert!((out.len() as i64 / 2 - 1600).abs() <= 1);
        assert_eq!(resample_pcm16(b"\x01\x02", 24_000, 24_000), b"\x01\x02");
        assert!(resample_pcm16(b"\x01", 24_000, 16_000).is_empty());
    }

    #[test]
    fn only_a_whole_stop_utterance_is_a_stop() {
        for stop in [
            "Stop.",
            "stop",
            "Stop, stop!",
            "hey pilot, stop please",
            "Okay stop",
            "Arrête !",
            "arrete",
            "توقف",
            "停止",
            "never mind",
            "[BLANK_AUDIO] stop",
        ] {
            assert!(is_stop(stop), "{stop}");
        }
        for request in [
            "Stop the timer",
            "stop at the next light",
            "please open Safari",
            "",
            "[BLANK_AUDIO]",
        ] {
            assert!(!is_stop(request), "{request}");
        }
    }

    #[test]
    fn transcripts_lose_their_noise_tags() {
        assert_eq!(clean_transcript("[BLANK_AUDIO]"), "");
        assert_eq!(clean_transcript("(coughs) open  mail ♪"), "open mail");
    }
}
