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

//! Sentences of Freefall's that a person or the model reads. Pilot says them
//! under its own name; the recordings have Freefall's.

use pilot_brain::prompt::AGENT_NAME;
use serde_json::Value;

const SENTENCES: &[&str] = &[
    "Freefall does not search the web",
    "Freefall runs a lock",
    "the screen Freefall sees",
    "Freefall needs Screen Recording",
    "Allow Freefall to do it?",
    "Freefall on this computer",
];

pub fn branded(text: &str) -> String {
    SENTENCES.iter().fold(text.to_string(), |t, s| {
        t.replace(s, &s.replace("Freefall", AGENT_NAME))
    })
}

/// Every string in `v`, as Pilot says it.
pub fn branded_value(v: &mut Value) {
    match v {
        Value::String(s) => *s = branded(s),
        Value::Array(a) => a.iter_mut().for_each(branded_value),
        Value::Object(o) => o.values_mut().for_each(branded_value),
        _ => {}
    }
}
