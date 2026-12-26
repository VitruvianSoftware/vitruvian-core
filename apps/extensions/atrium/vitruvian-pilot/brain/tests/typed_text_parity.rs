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

//! Typed-text privacy scrubber against Freefall's Python
//! (`fixtures/typed_text.json`, written by `fixtures/record_typed_text.py`).

use std::path::PathBuf;

use pilot_brain::typed_text;
use serde_json::Value;

fn fixture() -> Value {
    let path =
        PathBuf::from(std::env::var("TYPED_TEXT").expect("TYPED_TEXT points at the fixture"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn typed_text_matches_python() {
    let f = fixture();
    let c = &f["consts"];
    assert_eq!(
        c["max_values"].as_u64().unwrap() as usize,
        typed_text::MAX_VALUES
    );
    assert_eq!(
        c["min_value_chars"].as_u64().unwrap() as usize,
        typed_text::MIN_VALUE_CHARS
    );
    assert_eq!(
        c["word_only_below"].as_u64().unwrap() as usize,
        typed_text::WORD_ONLY_BELOW
    );
    assert_eq!(c["kinds"], serde_json::json!(typed_text::KINDS));

    for case in f["kind_of"].as_array().unwrap() {
        assert_eq!(
            typed_text::kind_of(
                case["value"].as_str().unwrap(),
                case["hint"].as_str().unwrap()
            ),
            case["out"].as_str().unwrap(),
            "{case}"
        );
    }

    for case in f["typed_kind"].as_array().unwrap() {
        assert_eq!(
            typed_text::typed_kind(case["reason"].as_str()),
            case["out"].as_str().unwrap(),
            "{case}"
        );
    }

    typed_text::forget_all();
    for case in f["placeholder"].as_array().unwrap() {
        assert_eq!(
            typed_text::placeholder(case["value"].as_str().unwrap(), case["kind"].as_str()),
            case["out"].as_str().unwrap(),
            "{case}"
        );
    }

    typed_text::forget_all();
    for case in f["stateless_scrub"].as_array().unwrap() {
        let text = case["text"].as_str().unwrap();
        assert_eq!(
            typed_text::scrub(text),
            case["out"].as_str().unwrap(),
            "stateless {text:?}"
        );
    }

    typed_text::forget_all();
    for r in f["remembered"].as_array().unwrap() {
        typed_text::remember(r["value"].as_str().unwrap(), r["kind"].as_str().unwrap());
    }
    for case in f["stateful_scrub"].as_array().unwrap() {
        let text = case["text"].as_str().unwrap();
        assert_eq!(
            typed_text::scrub(text),
            case["out"].as_str().unwrap(),
            "stateful {text:?}"
        );
    }

    for case in f["scrub_obj"].as_array().unwrap() {
        let keep: Vec<&str> = case["keep"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(
            typed_text::scrub_obj(&case["obj"], &keep),
            case["out"],
            "{case}"
        );
    }

    typed_text::forget_all();
    for i in 0..(typed_text::MAX_VALUES + 5) {
        typed_text::remember(&format!("secret_val_{i:04}"), "text");
    }
    let ev = &f["eviction"];
    assert_eq!(
        typed_text::scrub("secret_val_0000"),
        ev["oldest_dropped"].as_str().unwrap()
    );
    assert_eq!(
        typed_text::scrub("secret_val_0005"),
        ev["kept_boundary"].as_str().unwrap()
    );
    assert_eq!(
        typed_text::scrub(&format!("secret_val_{:04}", typed_text::MAX_VALUES + 4)),
        ev["newest_kept"].as_str().unwrap()
    );
    typed_text::forget_all();
}
