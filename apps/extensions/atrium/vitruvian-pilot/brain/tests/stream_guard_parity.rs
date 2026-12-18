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

//! The stream guard against Freefall's Python (`fixtures/stream_guard.json`,
//! written by `fixtures/record_stream_guard.py` from the pinned Python
//! brain): chunk sequences written for each rule (repeats, chunks ahead of a
//! gap, restarts that agree and that do not, negative offsets, too many
//! chunks out of order, plain text mixed with positioned chunks, accented
//! and astral characters), and replies cut by Freefall's own `unreliable()`
//! over several chunk sizes, seeds and restarts. After every chunk: the text
//! passed on and the guard's whole state.

use std::path::PathBuf;

use pilot_brain::stream_guard::{Chunk, StreamGuard};
use serde_json::Value;

fn fixture() -> Vec<Value> {
    let path =
        PathBuf::from(std::env::var("STREAM_GUARD").expect("STREAM_GUARD points at the fixture"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn chunk(v: &Value) -> Chunk {
    match v {
        Value::String(s) => Chunk::Plain(s.clone()),
        d => Chunk::Delta {
            text: d["text"].as_str().unwrap().into(),
            offset: d["offset"].as_i64().unwrap(),
            attempt: d["attempt"].as_i64().unwrap(),
        },
    }
}

#[test]
fn every_chunk_matches_python() {
    let cases = fixture();
    assert!(cases.len() >= 250, "{} cases", cases.len());
    let (mut steps, mut diverged, mut restarted, mut waiting) = (0, 0, 0, 0);
    let mut failures = vec![];
    for case in &cases {
        let name = case["name"].as_str().unwrap();
        let mut g = StreamGuard::new();
        for (i, (c, want)) in case["chunks"]
            .as_array()
            .unwrap()
            .iter()
            .zip(case["steps"].as_array().unwrap())
            .enumerate()
        {
            steps += 1;
            let out = g.feed(chunk(c));
            let got = serde_json::json!([
                out,
                g.attempt(),
                g.repeats,
                g.reordered,
                g.restarts,
                g.diverged(),
                g.missing(),
            ]);
            if &got != want {
                failures.push(format!("{name}, chunk {i} {c}: rust {got}, python {want}"));
                break;
            }
        }
        if g.text() != case["text"].as_str().unwrap() {
            failures.push(format!(
                "{name}: text {:?}, python {}",
                g.text(),
                case["text"]
            ));
        }
        diverged += usize::from(g.diverged().is_some());
        restarted += usize::from(g.restarts > 0);
        waiting += usize::from(g.missing() > 0);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // The fixture still covers what it was written for.
    assert!(steps >= 3800, "{steps} chunks");
    assert!(diverged >= 15, "{diverged} cases stop trusting the stream");
    assert!(restarted >= 125, "{restarted} cases start over");
    assert!(waiting >= 3, "{waiting} cases end with a gap");
}
