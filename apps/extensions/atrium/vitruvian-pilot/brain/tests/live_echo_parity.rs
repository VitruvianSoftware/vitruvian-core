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

//! Live echo matching and utterance cleanup parity against Freefall's Python
//! (`fixtures/live_echo.json`, written by `fixtures/record_live_echo.py`).

use std::path::PathBuf;

use base64::Engine as _;
use pilot_brain::live::echo::{PlaybackMatch, TranscriptEcho};
use pilot_brain::live::speech::{clean_transcript, is_stop};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn fixture() -> Value {
    let path = PathBuf::from(std::env::var("LIVE_ECHO").expect("LIVE_ECHO points at the fixture"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn playback_match_matches_python() {
    let f = fixture();
    let cases = f["playback"].as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let mut pb = PlaybackMatch::new();
        for (idx, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            match step["op"].as_str().unwrap() {
                "append" => {
                    let pcm = base64::engine::general_purpose::STANDARD
                        .decode(step["pcm"].as_str().unwrap())
                        .unwrap();
                    pb.append(&pcm, step["now"].as_f64().unwrap());
                }
                "clear" => pb.clear(),
                "filter" => {
                    let pcm = base64::engine::general_purpose::STANDARD
                        .decode(step["pcm"].as_str().unwrap())
                        .unwrap();
                    let out = pb.filter(&pcm, step["now"].as_f64().unwrap());
                    let zeroed = out.iter().all(|&b| b == 0) && out.len() == pcm.len();
                    assert_eq!(
                        zeroed,
                        step["zeroed"].as_bool().unwrap(),
                        "{name} step {idx}: zeroed mismatch"
                    );
                    assert_eq!(
                        sha256_hex(&out),
                        step["sha256"].as_str().unwrap(),
                        "{name} step {idx}: output bytes mismatch"
                    );
                }
                other => panic!("unknown playback op: {other}"),
            }
        }
    }
}

#[test]
fn transcript_echo_matches_python() {
    let f = fixture();
    let cases = f["transcript"].as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let window = case["window"].as_f64().unwrap();
        let mut echo = TranscriptEcho::new(window);
        for (idx, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            match step["op"].as_str().unwrap() {
                "note" => echo.note(
                    step["text"].as_str().unwrap(),
                    step["now"].as_f64().unwrap(),
                ),
                "clear" => echo.clear(),
                "is_echo" => {
                    let text = step["text"].as_str().unwrap();
                    let now = step["now"].as_f64().unwrap();
                    let got = echo.is_echo(text, now);
                    assert_eq!(
                        got,
                        step["result"].as_bool().unwrap(),
                        "{name} step {idx} ({text:?} @ {now})"
                    );
                }
                other => panic!("unknown transcript op: {other}"),
            }
        }
    }
}

#[test]
fn utterance_cleanup_and_stop_match_python() {
    let f = fixture();
    let cases = f["utterance"].as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let text = case["text"].as_str().unwrap();
        assert_eq!(
            clean_transcript(text),
            case["clean"].as_str().unwrap(),
            "clean_transcript({text:?})"
        );
        assert_eq!(
            is_stop(text),
            case["is_stop"].as_bool().unwrap(),
            "is_stop({text:?})"
        );
    }
}
