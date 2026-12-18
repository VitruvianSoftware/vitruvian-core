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

//! Freefall's `brain/stream_guard.py`: run each streamed line once.
//!
//! A planner's reply reaches the brain as text chunks, and the brain runs
//! each command line as soon as it is complete. Transports can hand over the
//! same text twice: a chunk delivered again, chunks out of order, a reconnect
//! or a retried turn that starts the reply over. Without a guard the parser
//! would see `click 10 20` twice and click twice.
//!
//! A provider that can see repeats sends [`Chunk::Delta`]s: text with its
//! offset in the reply and the attempt it belongs to. [`StreamGuard`] turns
//! them back into the reply's text, in order and once:
//!
//! - a chunk the brain already has (same offset, same text) is dropped;
//! - a chunk that arrives ahead of a gap waits until the gap is filled;
//! - a new attempt passes on only the text beyond what already ran, after
//!   checking that it starts with that text. A new attempt that disagrees
//!   with lines that already ran is a different plan: the guard says so
//!   ([`StreamGuard::diverged`]) and the turn stops, so the planner looks at
//!   the screen again instead of running half of two plans.
//!
//! [`Chunk::Plain`] text carries no position and passes through unchanged:
//! the model may write the same line twice on purpose (scroll down, then
//! scroll down). Offsets count characters (Unicode scalar values), as
//! Python's string indices do.

use std::collections::BTreeMap;

/// Chunks waiting for a gap; beyond this the stream is broken.
pub const MAX_PENDING: usize = 256;

const DIFFERENT: &str = "the same part of the reply arrived with different text";
const STARTED_OVER: &str = "the model started its reply over with different lines";

/// One piece of a planner's reply as the provider hands it over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chunk {
    /// Text with no position (Python: a plain `str`).
    Plain(String),
    /// `providers.base.Delta`: text at `offset` characters into the reply's
    /// text for `attempt`. A provider that starts the reply over counts
    /// `attempt` up and starts again at offset 0.
    Delta {
        text: String,
        offset: i64,
        attempt: i64,
    },
}

/// `StreamGuard`: the reply's text, in order and once.
#[derive(Debug, Default)]
pub struct StreamGuard {
    /// What was passed on: the reply as the parser sees it.
    text: Vec<char>,
    attempt: i64,
    /// This attempt's text, contiguous from offset 0.
    got: Vec<char>,
    /// Offset -> text, ahead of a gap.
    pending: BTreeMap<usize, Vec<char>>,
    /// Chunks dropped as already seen.
    pub repeats: usize,
    /// Chunks that waited for an earlier one.
    pub reordered: usize,
    /// Attempts after the first.
    pub restarts: usize,
    diverged: Option<&'static str>,
}

impl StreamGuard {
    pub fn new() -> StreamGuard {
        StreamGuard::default()
    }

    /// The text passed on so far.
    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    /// The attempt the guard is reading.
    pub fn attempt(&self) -> i64 {
        self.attempt
    }

    /// Why the stream cannot be trusted, once it cannot.
    pub fn diverged(&self) -> Option<&'static str> {
        self.diverged
    }

    /// Chunks still waiting for a gap that was never filled.
    pub fn missing(&self) -> usize {
        self.pending.len()
    }

    /// The new text to pass on ("" when the chunk adds nothing yet).
    pub fn feed(&mut self, chunk: Chunk) -> String {
        if self.diverged.is_some() {
            return String::new();
        }
        let (text, offset, attempt) = match chunk {
            Chunk::Plain(s) => {
                self.got.extend(s.chars());
                return self.emit();
            }
            Chunk::Delta {
                text,
                offset,
                attempt,
            } => (text, offset, attempt),
        };
        if attempt < self.attempt {
            self.repeats += 1; // a late chunk from an attempt that was replaced
            return String::new();
        }
        if attempt > self.attempt {
            self.attempt = attempt;
            self.restarts += 1;
            self.got.clear();
            self.pending.clear();
        }
        let Ok(o) = usize::try_from(offset) else {
            return self.stop("a chunk with a negative offset");
        };
        let s: Vec<char> = text.chars().collect();
        let end = o + s.len();
        let have = self.got.len();
        if end <= have {
            if self.got[o..end] != s[..] {
                return self.stop(DIFFERENT);
            }
            self.repeats += 1;
            return String::new();
        }
        if o > have {
            if let Some(waiting) = self.pending.get(&o) {
                if *waiting != s {
                    return self.stop(DIFFERENT);
                }
                self.repeats += 1;
                return String::new();
            }
            if self.pending.len() >= MAX_PENDING {
                return self.stop("too many chunks out of order");
            }
            self.pending.insert(o, s);
            self.reordered += 1;
            return String::new();
        }
        if self.got[o..] != s[..have - o] {
            return self.stop(DIFFERENT);
        }
        self.got.extend_from_slice(&s[have - o..]);
        self.drain();
        self.emit()
    }

    /// Chunks that waited for a gap this one filled, in offset order.
    fn drain(&mut self) {
        while !self.pending.is_empty() {
            let have = self.got.len();
            let ready: Vec<usize> = self.pending.range(..=have).map(|(o, _)| *o).collect();
            if ready.is_empty() {
                return;
            }
            for o in ready {
                let s = self.pending.remove(&o).expect("a waiting chunk");
                let have = self.got.len();
                if o + s.len() <= have {
                    if self.got[o..o + s.len()] != s[..] {
                        self.stop(DIFFERENT);
                        return;
                    }
                    continue;
                }
                if self.got[o..] != s[..have - o] {
                    self.stop(DIFFERENT);
                    return;
                }
                self.got.extend_from_slice(&s[have - o..]);
            }
        }
    }

    /// The part of this attempt beyond what already ran, once this attempt
    /// agrees with everything that ran.
    fn emit(&mut self) -> String {
        if self.diverged.is_some() {
            return String::new();
        }
        let n = self.text.len();
        if self.got.len() <= n {
            if self.text[..self.got.len()] != self.got[..] {
                return self.stop(STARTED_OVER);
            }
            return String::new();
        }
        if self.got[..n] != self.text[..] {
            return self.stop(STARTED_OVER);
        }
        let new: String = self.got[n..].iter().collect();
        self.text.extend_from_slice(&self.got[n..]);
        new
    }

    fn stop(&mut self, why: &'static str) -> String {
        self.diverged = Some(why);
        self.pending.clear();
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str, offset: i64, attempt: i64) -> Chunk {
        Chunk::Delta {
            text: text.into(),
            offset,
            attempt,
        }
    }

    #[test]
    fn a_repeated_line_runs_once_and_a_restart_only_adds() {
        let mut g = StreamGuard::new();
        assert_eq!(g.feed(d("click 10\n", 0, 0)), "click 10\n");
        assert_eq!(g.feed(d("click 10\n", 0, 0)), "");
        assert_eq!(g.feed(d("click 10\ndone\n", 0, 1)), "done\n");
        assert_eq!((g.repeats, g.restarts, g.diverged()), (1, 1, None));
    }

    #[test]
    fn a_restart_with_other_lines_is_not_trusted() {
        let mut g = StreamGuard::new();
        g.feed(d("click 10\n", 0, 0));
        assert_eq!(g.feed(d("click 99\n", 0, 1)), "");
        assert_eq!(g.diverged(), Some(STARTED_OVER));
        assert_eq!(g.feed(Chunk::Plain("done\n".into())), "");
    }
}
