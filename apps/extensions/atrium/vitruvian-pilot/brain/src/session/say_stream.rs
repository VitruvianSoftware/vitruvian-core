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

//! A say line's words while the model still writes it (loop.py `say_so_far`,
//! dispatch.py `SayStream`), for a client that shows them.

use super::*;
use freefall_lines::commands::{Parsed, parse_line};

/// `SAY_STREAM_GAP_S`: at most one update per this long after the first.
const GAP: Duration = Duration::from_millis(30);

/// The text of the say line the parser's buffer holds while it streams, read
/// by the same parser as the complete line: the buffer with its closing quote
/// added. None when it is not (yet) a say line with text, or the text cannot
/// be read yet (an escape cut in half).
fn say_so_far(parser: &LineParser) -> Option<String> {
    let s = freefall_pycompat::text::strip(&parser.buffer);
    let word = s.get(..3)?;
    if parser.thinking || !word.eq_ignore_ascii_case("say") {
        return None;
    }
    let q = s[3..]
        .trim_start_matches([' ', ':'])
        .chars()
        .find(|c| *c == '"' || *c == '\'')?;
    [s.to_string(), format!("{s}{q}")]
        .iter()
        .find_map(|line| {
            match parse_line(
                line,
                parser.width,
                parser.height,
                parser.count,
                None,
                parser.windows_keys,
            ) {
                Some(Parsed::Command(c)) if c.verb == "say" => Some(text_arg(&c)),
                _ => None,
            }
        })
        .filter(|text| !freefall_pycompat::text::strip(text).is_empty())
}

/// One reply's streamed words. Dropped with words still showing (the turn
/// ended, failed or was stopped before their line ran), it takes them back.
pub(super) struct SayStream<'a> {
    session: &'a Session,
    shows: bool,
    quiet: bool,
    /// The words of the say line streaming now, as last shown.
    words: Option<(String, Instant)>,
    /// The client shows words whose line has not run.
    open: bool,
}

impl<'a> SayStream<'a> {
    pub(super) fn new(session: &'a Session, quiet: bool) -> SayStream<'a> {
        let s = session.inner.lock().unwrap();
        SayStream {
            session,
            shows: s.capabilities.iter().any(|c| c == "say.stream"),
            quiet,
            words: None,
            open: false,
        }
    }

    /// A chunk ended a line. A streamed line that runs as a say line replaces
    /// its words when it runs; read as anything else, its words go now.
    pub(super) fn line_ended(&mut self, first: Option<&Parsed>) {
        if self.words.take().is_some()
            && !matches!(first, Some(Parsed::Command(c)) if c.verb == "say")
        {
            self.withdraw();
        }
    }

    /// Shows what the buffer holds of a say line that is next to run.
    pub(super) fn partial(&mut self, parser: &LineParser) {
        if !self.shows || self.quiet {
            return;
        }
        let Some(text) = say_so_far(parser) else {
            return;
        };
        let due = self
            .words
            .as_ref()
            .is_none_or(|(shown, at)| *shown != text && at.elapsed() >= GAP);
        if due {
            self.session.emit("say.partial", json!({ "text": text }));
            self.words = Some((text, Instant::now()));
            self.open = true;
        }
    }

    /// The complete line ran: its `say` replaced the words.
    pub(super) fn said(&mut self) {
        self.open = false;
    }

    fn withdraw(&mut self) {
        if std::mem::take(&mut self.open) {
            self.session
                .emit("say.partial", json!({ "text": "", "withdrawn": true }));
        }
    }
}

impl Drop for SayStream<'_> {
    fn drop(&mut self) {
        self.withdraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn so_far(buffer: &str) -> Option<String> {
        let mut p = LineParser::new(Some(1280), Some(800), "pixels", None, false).unwrap();
        p.buffer = buffer.into();
        say_so_far(&p)
    }

    #[test]
    fn only_a_say_line_with_text_shows() {
        assert_eq!(so_far("say \"Hel").as_deref(), Some("Hel"));
        assert_eq!(so_far("  SAY 'Hi th").as_deref(), Some("Hi th"));
        assert_eq!(so_far("say \"Done.\"").as_deref(), Some("Done."));
        for none in [
            "",
            "sa",
            "say",
            "say \"",
            "say \"  ",
            "type \"Hel",
            "say \"a\\",
        ] {
            assert_eq!(so_far(none), None, "{none:?}");
        }
    }
}
