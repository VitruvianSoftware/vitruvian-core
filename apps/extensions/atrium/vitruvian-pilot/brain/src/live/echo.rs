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

//! Conservative echo matching for Live: playback audio (OpenAI) and
//! transcripts (Freefall's `live/echo.py`).

use std::sync::LazyLock;

use fancy_regex::Regex;
use freefall_pycompat::text::round;

use super::speech::{clean_transcript, norm, stop_words};

const RATE: usize = 24_000;
const STRIDE: usize = 8; // 3 kHz after averaging. Keep the search small on the audio path.
const LAG: f64 = 0.4; // delivery to the client, output buffering and room echo
/// A packet is zeroed only when what is left after removing the echo is at
/// most 2% of its energy (about 17 dB down). A user's voice 6 to 10 dB under
/// the echo leaves 9 to 20% and goes through, so a soft "stop" still interrupts.
const RESIDUAL: f64 = 0.02;
/// Keep at most 12 s (576 KB), even if delivery outruns playback.
const MAX_REF_BYTES: usize = 12 * 2 * RATE;

fn samples(pcm: &[u8]) -> Vec<i128> {
    pcm.as_chunks::<2>()
        .0
        .iter()
        .map(|b| i128::from(i16::from_le_bytes([b[0], b[1]])))
        .collect()
}

fn downsample(pcm: &[u8]) -> Vec<i128> {
    let s = samples(pcm);
    if s.len() < STRIDE {
        return Vec::new();
    }
    s.as_chunks::<STRIDE>()
        .0
        .iter()
        .map(|chunk| chunk.iter().copied().sum())
        .collect()
}

fn dot(a: &[i128], b: &[i128]) -> i128 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Match mic chunks against recent PCM16 playback without muting barge-in.
///
/// Audio can arrive faster than it plays. Track the expected playout end,
/// keeping a bounded reference for the queued reply plus the acoustic delay.
/// Never retain the user's mic audio.
#[derive(Debug, Clone, Default)]
pub struct PlaybackMatch {
    reference: Vec<u8>,
    end: f64,
    delay: Option<isize>,
}

impl PlaybackMatch {
    pub fn new() -> PlaybackMatch {
        PlaybackMatch::default()
    }

    pub fn clear(&mut self) {
        self.reference.clear();
        self.end = 0.0;
        self.delay = None;
    }

    pub fn append(&mut self, pcm: &[u8], now: f64) {
        if pcm.is_empty() || !pcm.len().is_multiple_of(2) {
            return;
        }
        if now > self.end + LAG {
            self.clear();
        }
        self.end = now.max(self.end) + pcm.len() as f64 / (2 * RATE) as f64;
        self.reference.extend_from_slice(pcm);
        if self.reference.len() > MAX_REF_BYTES {
            let drop_n = self.reference.len() - MAX_REF_BYTES;
            self.reference.drain(..drop_n);
        }
    }

    pub fn filter(&mut self, pcm: &[u8], now: f64) -> Vec<u8> {
        if now > self.end + LAG {
            self.clear();
        }
        // The app sends 20–40 ms. Pass short tails and unexpected packets through.
        if self.reference.is_empty()
            || !(960..=1920).contains(&pcm.len())
            || !pcm.len().is_multiple_of(2)
        {
            return pcm.to_vec();
        }
        let queued_samples = round(0.0_f64.max(self.end - now) * RATE as f64) as isize;
        let end = self.reference.len() as isize - queued_samples * 2;
        if end < pcm.len() as isize {
            return pcm.to_vec();
        }
        let end_u = end as usize;
        let start = end_u.saturating_sub(pcm.len() + ((LAG * RATE as f64) as usize) * 2);
        let mic = downsample(pcm);
        let power = dot(&mic, &mic);
        if power == 0 {
            return pcm.to_vec();
        }
        let ref_ds = downsample(&self.reference[start..end_u]);
        let n = mic.len();
        if ref_ds.len() < n {
            self.delay = None;
            return pcm.to_vec();
        }
        let mut energy = dot(&ref_ds[..n], &ref_ds[..n]);
        // Predict where this packet would land with zero device latency.
        let expected = round((now - self.end) * RATE as f64) as isize
            + ((self.reference.len() - pcm.len()) / 2) as isize;
        let mut best = 0.76_f64 * 0.76_f64;
        let mut offset: Option<isize> = None;
        for i in 0..=(ref_ds.len() - n) {
            if i > 0 {
                energy += ref_ds[i + n - 1] * ref_ds[i + n - 1] - ref_ds[i - 1] * ref_ds[i - 1];
            }
            if energy > power {
                let d = dot(&mic, &ref_ds[i..i + n]);
                let mut score = (d * d) as f64 / ((power * energy) as f64);
                let candidate = (start / 2 + i * STRIDE) as isize;
                if let Some(delay) = self.delay
                    && (expected - candidate - delay).abs() < (RATE / 40) as isize
                {
                    score *= 1.08;
                }
                if score > best {
                    best = score;
                    offset = Some(candidate);
                }
            }
        }
        let Some(offset) = offset else {
            self.delay = None;
            return pcm.to_vec();
        };

        // A similar pitch alone isn't enough. Check the original samples,
        // relaxing the match only for consecutive chunks at the same delay.
        let delay = expected - offset;
        let aligned = self
            .delay
            .is_some_and(|prev| (delay - prev).abs() < (RATE / 40) as isize);
        self.delay = if best >= 0.85_f64 * 0.85_f64 {
            Some(delay)
        } else {
            None
        };
        let threshold = if aligned { 0.92_f64 } else { 0.98_f64 };
        let raw = samples(pcm);
        let target = dot(&raw, &raw);
        let first = (offset - (STRIDE / 2) as isize).max(0) as usize;
        let last = (offset + (STRIDE / 2) as isize).max(0) as usize;
        let slice_start = (first * 2).min(self.reference.len());
        let slice_end = (last * 2 + pcm.len()).min(self.reference.len());
        let reference = samples(&self.reference[slice_start..slice_end]);
        if reference.len() < raw.len() {
            return pcm.to_vec();
        }
        let target_f = target as f64;
        for i in 0..=(reference.len() - raw.len()) {
            let part = &reference[i..i + raw.len()];
            let strength = dot(part, part);
            if strength <= target {
                continue;
            }
            let d = dot(&raw, part);
            let fit = (d * d) as f64;
            let strength_f = strength as f64;
            // Correlated is not enough: a soft "stop" under a loud echo still
            // correlates. Zero the packet only when nearly nothing is left
            // once the echo (the best-scaled playback) is taken out of it.
            let residual = target_f - fit / strength_f;
            if fit >= threshold * threshold * strength_f * target_f
                && residual <= RESIDUAL * target_f
            {
                return vec![0u8; pcm.len()];
            }
        }
        pcm.to_vec()
    }
}

/// A transcript is Vitruvian Pilot's own words coming back only when it is
/// long and made almost entirely of something it said moments ago. Short or
/// loose matches stay with the user: "open the Downloads folder" after asking
/// "Should I open the Downloads folder?" is a request, not an echo.
pub const ECHO_WINDOW_S: f64 = 10.0;
const ECHO_MIN_WORDS: usize = 6; // or the whole reply, when it is shorter (but never under 4)
const ECHO_FLOOR_WORDS: usize = 4;
const ECHO_COVER: f64 = 0.8;
const ECHO_KEEP: usize = 8; // replies remembered
const ECHO_MAX_WORDS: usize = 400;

/// Scripts written without spaces: one token per character (`_NO_SPACE`).
fn is_no_space(c: char) -> bool {
    matches!(
        c,
        '\u{3040}'..='\u{30ff}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
    )
}

static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\u{3040}-\u{30ff}\u{3400}-\u{4dbf}\u{4e00}-\u{9fff}\u{f900}-\u{faff}]|[^\s\u{3040}-\u{30ff}\u{3400}-\u{4dbf}\u{4e00}-\u{9fff}\u{f900}-\u{faff}]+")
        .expect("a valid pattern")
});

fn words(text: &str) -> Vec<String> {
    let cleaned = norm(&clean_transcript(text));
    TOKENS
        .find_iter(&cleaned)
        .flatten()
        .take(ECHO_MAX_WORDS)
        .map(|m| m.as_str().to_string())
        .collect()
}

/// Speech to text hears "I scrolled ... and clicked" as "Scroll ... and click":
/// compare stems, with tense, plural and person set aside.
fn person(w: &str) -> Option<&'static str> {
    Some(match w {
        "i" | "you" | "we" | "me" | "us" => "_p",
        "my" | "your" | "our" => "_pp",
        _ => return None,
    })
}

static DOUBLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([b-df-hj-np-tv-z])\1$").expect("a valid pattern"));

/// A user answering an offer starts with one of these; our own reply rarely
/// does. "Yes, scroll to the bottom..." after "Should I scroll to the
/// bottom...?" is the user.
const ANSWERS: &[&str] = &[
    "yes", "yeah", "yep", "ok", "okay", "sure", "please", "no", "nope", "oui", "si", "sí", "ja",
    "نعم",
];

fn stem(word: &str) -> String {
    if let Some(p) = person(word) {
        return p.to_string();
    }
    let w = word.strip_suffix("'s").unwrap_or(word);
    if !w.is_ascii() || w.len() <= 3 {
        return w.to_string();
    }
    let mut out = w.to_string();
    for (suffix, keep) in [
        ("ies", "y"),
        ("ied", "y"),
        ("ing", ""),
        ("ed", ""),
        ("s", ""),
    ] {
        if out.ends_with(suffix) && out.len() - suffix.len() >= 3 && !out.ends_with("ss") {
            let new_len = out.len() - suffix.len();
            out.truncate(new_len);
            out.push_str(keep);
            break;
        }
    }
    let out = DOUBLE.replace(&out, "$1").into_owned(); // stopped -> stopp -> stop
    // A final e goes on both sides: saved/save -> sav, files/file -> fil.
    if out.len() > 3 && out.ends_with('e') {
        out[..out.len() - 1].to_string()
    } else {
        out
    }
}

fn says_stop(words: &[String]) -> bool {
    let stops = stop_words();
    if words.iter().any(|w| stops.contains(w.as_str())) {
        return true;
    }
    if words
        .windows(2)
        .any(|pair| stops.contains(format!("{} {}", pair[0], pair[1]).as_str()))
    {
        return true;
    }
    let joined = words.concat(); // CJK stop words come in as single characters
    stops
        .iter()
        .any(|w| w.chars().count() > 1 && w.chars().all(is_no_space) && joined.contains(w.as_str()))
}

/// Longest common subsequence of two word lists.
fn common(a: &[String], b: &[String]) -> usize {
    let mut prev = vec![0usize; b.len() + 1];
    for x in a {
        let mut cur = Vec::with_capacity(b.len() + 1);
        cur.push(0);
        for (j, y) in b.iter().enumerate() {
            cur.push(if x == y {
                prev[j] + 1
            } else {
                prev[j + 1].max(cur[j])
            });
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Drops a user transcript that is Vitruvian Pilot's own recent words.
///
/// `note` takes what Vitruvian Pilot said or showed (a Live reply, a say line)
/// and anything else known to be playing; `is_echo` answers for a final user
/// transcript. An utterance with a stop word in it is never an echo, so a
/// spoken "stop" always reaches the agent. Pure and clock-injected.
#[derive(Debug, Clone)]
pub struct TranscriptEcho {
    window: f64,
    recent: Vec<(f64, Vec<String>)>,
}

impl Default for TranscriptEcho {
    fn default() -> TranscriptEcho {
        TranscriptEcho::new(ECHO_WINDOW_S)
    }
}

impl TranscriptEcho {
    pub fn new(window: f64) -> TranscriptEcho {
        TranscriptEcho {
            window,
            recent: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.recent.clear();
    }

    pub fn note(&mut self, text: &str, now: f64) {
        let ws = words(text);
        if ws.len() >= ECHO_FLOOR_WORDS {
            self.recent
                .push((now, ws.iter().map(|w| stem(w)).collect()));
            if self.recent.len() > ECHO_KEEP {
                let drop_n = self.recent.len() - ECHO_KEEP;
                self.recent.drain(..drop_n);
            }
        }
    }

    pub fn is_echo(&mut self, text: &str, now: f64) -> bool {
        self.recent.retain(|(t, _)| now - *t <= self.window);
        let ws = words(text);
        // The stop check reads the words as heard: "stopped" is not a stop.
        if ws.len() < ECHO_FLOOR_WORDS || says_stop(&ws) {
            return false;
        }
        let heard: Vec<String> = ws.iter().map(|w| stem(w)).collect();
        for (_, said) in &self.recent {
            if ANSWERS.contains(&ws[0].as_str()) && said[0] != stem(&ws[0]) {
                continue; // an answer to this reply, not the reply
            }
            let need = ECHO_FLOOR_WORDS.max(ECHO_MIN_WORDS.min(said.len()));
            let c = common(&heard, said);
            if c >= need && c as f64 >= ECHO_COVER * heard.len() as f64 {
                return true;
            }
        }
        false
    }
}
