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

//! The MCP stdio transport: one JSON-RPC message per line, `\n`-separated,
//! with a cap on how long one line may be so a runaway client cannot make
//! the server buffer without bound.

use std::io::{BufRead, Write};

/// What one read from the input produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    /// The input ended with nothing pending.
    Eof,
    /// One whole line is in the buffer, without its `\n`.
    Line,
    /// The line was longer than the cap. It was read to its end and thrown
    /// away, so the next read starts at the next message.
    TooLong,
}

/// Reads one line into `buf` (cleared first, newline dropped), keeping at
/// most `max_len` bytes of it. A last line without a trailing newline still
/// counts as a line.
pub fn read_frame(
    r: &mut dyn BufRead,
    buf: &mut Vec<u8>,
    max_len: usize,
) -> std::io::Result<Frame> {
    buf.clear();
    let mut too_long = false;
    loop {
        let chunk = r.fill_buf()?;
        if chunk.is_empty() {
            return Ok(match (buf.is_empty(), too_long) {
                (_, true) => Frame::TooLong,
                (true, false) => Frame::Eof,
                (false, false) => Frame::Line,
            });
        }
        let (take, done) = match chunk.iter().position(|b| *b == b'\n') {
            Some(i) => (i, true),
            None => (chunk.len(), false),
        };
        if !too_long {
            if buf.len() + take > max_len {
                too_long = true;
                buf.clear();
            } else {
                buf.extend_from_slice(&chunk[..take]);
            }
        }
        r.consume(take + usize::from(done));
        if done {
            return Ok(if too_long {
                Frame::TooLong
            } else {
                Frame::Line
            });
        }
    }
}

/// One incoming line, as handed to a [`serve`] handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Incoming<'a> {
    /// A non-blank line of UTF-8 text: one message to parse.
    Message(&'a str),
    /// A line longer than the cap (already discarded).
    TooLong,
    /// A line that is not UTF-8.
    NotUtf8,
}

/// Reads lines from `input` until it ends, hands each to `handler`, and
/// writes whatever reply it returns to `output` followed by `\n`, in one
/// write and flushed, so a reader never sees half a message. Blank lines are
/// skipped without calling the handler; a `None` reply (a notification)
/// writes nothing.
pub fn serve<F>(
    input: &mut dyn BufRead,
    output: &mut dyn Write,
    max_len: usize,
    mut handler: F,
) -> std::io::Result<()>
where
    F: FnMut(Incoming<'_>) -> Option<String>,
{
    let mut buf = Vec::new();
    loop {
        let reply = match read_frame(input, &mut buf, max_len)? {
            Frame::Eof => return Ok(()),
            Frame::TooLong => handler(Incoming::TooLong),
            Frame::Line => match std::str::from_utf8(&buf) {
                Ok(text) if text.trim().is_empty() => None,
                Ok(text) => handler(Incoming::Message(text)),
                Err(_) => handler(Incoming::NotUtf8),
            },
        };
        if let Some(mut line) = reply {
            line.push('\n');
            output.write_all(line.as_bytes())?;
            output.flush()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{error_envelope, result_envelope, Method, INVALID_REQUEST, PARSE_ERROR};
    use std::io::{BufReader, Cursor};

    fn frames(input: &[u8], max_len: usize, cap: usize) -> Vec<(Frame, Vec<u8>)> {
        // A tiny BufReader capacity forces lines to span many fill_buf calls.
        let mut r = BufReader::with_capacity(cap, Cursor::new(input.to_vec()));
        let mut buf = Vec::new();
        let mut out = Vec::new();
        loop {
            let f = read_frame(&mut r, &mut buf, max_len).unwrap();
            out.push((f, buf.clone()));
            if f == Frame::Eof {
                return out;
            }
        }
    }

    #[test]
    fn lines_split_on_newlines_whatever_the_buffer_size() {
        for cap in [1, 2, 3, 7, 64] {
            let got = frames(b"one\ntwo\n\nthree", 100, cap);
            assert_eq!(
                got,
                vec![
                    (Frame::Line, b"one".to_vec()),
                    (Frame::Line, b"two".to_vec()),
                    (Frame::Line, b"".to_vec()),
                    (Frame::Line, b"three".to_vec()),
                    (Frame::Eof, b"".to_vec()),
                ],
                "buffer capacity {cap}"
            );
        }
    }

    #[test]
    fn empty_input_is_eof() {
        assert_eq!(frames(b"", 10, 4), vec![(Frame::Eof, vec![])]);
    }

    #[test]
    fn a_carriage_return_stays_in_the_line() {
        assert_eq!(frames(b"a\r\n", 10, 4)[0], (Frame::Line, b"a\r".to_vec()));
    }

    #[test]
    fn an_overlong_line_is_dropped_and_the_next_one_still_reads() {
        for cap in [1, 4, 64] {
            let got = frames(b"0123456789abc\nok\n0123456789abc", 10, cap);
            assert_eq!(
                got,
                vec![
                    (Frame::TooLong, vec![]),
                    (Frame::Line, b"ok".to_vec()),
                    (Frame::TooLong, vec![]),
                    (Frame::Eof, vec![]),
                ],
                "buffer capacity {cap}"
            );
        }
    }

    #[test]
    fn a_line_exactly_at_the_cap_fits() {
        assert_eq!(
            frames(b"0123456789\n", 10, 3)[0],
            (Frame::Line, b"0123456789".to_vec())
        );
        assert_eq!(frames(b"0123456789x\n", 10, 3)[0], (Frame::TooLong, vec![]));
    }

    /// A toy server built only from this crate: what a real one does with
    /// its own JSON parser, done here by matching text.
    fn toy(msg: Incoming<'_>) -> Option<String> {
        let text = match msg {
            Incoming::Message(t) => t,
            Incoming::TooLong => return Some(error_envelope("null", INVALID_REQUEST, "too long")),
            Incoming::NotUtf8 => return Some(error_envelope("null", PARSE_ERROR, "not UTF-8")),
        };
        if crate::is_batch(text) {
            return Some(error_envelope(
                "null",
                INVALID_REQUEST,
                "batches are not supported",
            ));
        }
        let method = text.split("\"method\":\"").nth(1)?.split('"').next()?;
        let id = text
            .split("\"id\":")
            .nth(1)
            .map(|s| s.split([',', '}']).next().unwrap());
        match (Method::parse(method), id) {
            (m, _) if m.is_notification() => None,
            (_, None) => None,
            (Method::Initialize, Some(id)) => {
                Some(result_envelope(id, r#"{"protocolVersion":"2025-06-18"}"#))
            }
            (Method::Ping, Some(id)) => Some(result_envelope(id, "{}")),
            (Method::ToolsList, Some(id)) => Some(result_envelope(id, r#"{"tools":[]}"#)),
            (Method::ToolsCall, Some(id)) => Some(result_envelope(
                id,
                r#"{"content":[{"type":"text","text":"done"}],"isError":false}"#,
            )),
            (other, Some(id)) => Some(error_envelope(
                id,
                crate::METHOD_NOT_FOUND,
                &format!("method not found: {}", other.as_str()),
            )),
        }
    }

    fn run(input: &[u8], max_len: usize) -> String {
        let mut out = Vec::new();
        serve(&mut Cursor::new(input.to_vec()), &mut out, max_len, toy).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn a_session_answers_requests_and_stays_quiet_for_notifications() {
        let input = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "\n",
            "\n",
            "   \n",
            r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"x"}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":5,"method":"nope"}"#,
        );
        let got = run(input.as_bytes(), 1024);
        let lines: Vec<&str> = got.lines().collect();
        assert_eq!(
            lines,
            vec![
                r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18"}}"#,
                r#"{"jsonrpc":"2.0","id":2,"result":{}}"#,
                r#"{"jsonrpc":"2.0","id":3,"result":{"tools":[]}}"#,
                r#"{"jsonrpc":"2.0","id":4,"result":{"content":[{"type":"text","text":"done"}],"isError":false}}"#,
                r#"{"jsonrpc":"2.0","id":5,"error":{"code":-32601,"message":"method not found: nope"}}"#,
            ]
        );
        assert!(got.ends_with('\n'));
    }

    #[test]
    fn bad_lines_get_errors_and_the_session_goes_on() {
        let mut input = b"[{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}]\n".to_vec();
        input.extend_from_slice(b"\xff\xfe\n");
        input.extend_from_slice(&[b'x'; 50]);
        input.push(b'\n');
        input.extend_from_slice(br#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#);
        input.push(b'\n');
        let got = run(&input, 45);
        let lines: Vec<&str> = got.lines().collect();
        assert_eq!(
            lines,
            vec![
                r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"batches are not supported"}}"#,
                r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"not UTF-8"}}"#,
                r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"too long"}}"#,
                r#"{"jsonrpc":"2.0","id":9,"result":{}}"#,
            ]
        );
    }

    #[test]
    fn blank_lines_never_reach_the_handler() {
        let mut calls = 0;
        let mut out = Vec::new();
        serve(
            &mut Cursor::new(b"\n \n\t\n".to_vec()),
            &mut out,
            10,
            |_| {
                calls += 1;
                None
            },
        )
        .unwrap();
        assert_eq!(calls, 0);
        assert!(out.is_empty());
    }

    struct BrokenPipe;

    impl Write for BrokenPipe {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_write_error_ends_the_loop_with_that_error() {
        let err = serve(
            &mut Cursor::new(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n".to_vec()),
            &mut BrokenPipe,
            100,
            toy,
        )
        .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe);
    }
}
