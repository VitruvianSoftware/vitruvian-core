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

//! Thin adapter over `vitruvian_pycompat::json` (`loads_codepoints`), preserving
//! `gen_tokens`'s `MAX_DEPTH = 9_994`, lone surrogates via `PyStr`, and
//! CPython 3.12 `Exc` mapping.

use crate::pyerr::Exc;
use crate::pystr::{BigInt, PyStr, MAX_STR_DIGITS};
use crate::value::{Dict, Value};
use vitruvian_pycompat::json::{loads_codepoints, CodepointLoadOptions};
pub use vitruvian_pycompat::json::{JsonBuilder, JsonError};

/// How deep arrays and objects may nest before the C scanner's recursion
/// guard stops it: what is left of CPython 3.12's C recursion budget (10000)
/// once gen_tokens-py's launcher (Bazel's bootstrap, runpy) and json.loads
/// have taken theirs. Measured; the parity test holds both sides of the
/// edge. (`python3 gen_tokens.py`, with no launcher, allows 9997.)
pub const MAX_DEPTH: usize = 9_994;

/// Builds gen_tokens's own value (a `Dict` with its index, `PyStr` code
/// points, an unbounded `BigInt`) from the shared parser's tree.
struct ToValue;

impl JsonBuilder<PyStr> for ToValue {
    type Out = Value;
    fn null(&mut self) -> Value {
        Value::Null
    }
    fn bool(&mut self, b: bool) -> Value {
        Value::Bool(b)
    }
    fn int(&mut self, text: &str) -> Value {
        let (neg, digits) = match text.strip_prefix('-') {
            Some(d) => (true, d),
            None => (false, text),
        };
        Value::Int(BigInt::from_digits(neg, digits))
    }
    fn float(&mut self, f: f64) -> Value {
        Value::Float(f)
    }
    fn str(&mut self, s: PyStr) -> Value {
        Value::Str(s)
    }
    fn arr(&mut self, items: Vec<Value>) -> Value {
        Value::List(items)
    }
    fn obj(&mut self, entries: Vec<(PyStr, Value)>) -> Value {
        let mut out = Dict::new();
        for (k, v) in entries {
            out.insert(k, v);
        }
        Value::Dict(out)
    }
}

fn convert_error(err: JsonError) -> Exc {
    let (class, msg) = err.python_exception();
    Exc::new(class, msg)
}

/// `json.loads(text)`.
pub fn loads(text: &[u32]) -> Result<Value, Exc> {
    let opts = CodepointLoadOptions {
        max_depth: Some(MAX_DEPTH),
        max_int_digits: Some(MAX_STR_DIGITS),
    };
    loads_codepoints(text, &opts)
        .map(|v| v.convert(&mut ToValue))
        .map_err(convert_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pystr::{self, ps};

    fn err(t: &str) -> String {
        let e = loads(&ps(t)).unwrap_err();
        format!("{}: {}", e.class, pystr::backslashreplace(&e.msg))
    }

    #[test]
    fn errors_match_cpython() {
        assert_eq!(
            err("[1,]"),
            "json.decoder.JSONDecodeError: Expecting value: line 1 column 4 (char 3)"
        );
        assert_eq!(
            err("{\"a\":1,}"),
            "json.decoder.JSONDecodeError: Expecting property name enclosed in double quotes: line 1 column 8 (char 7)"
        );
        assert_eq!(
            err("\u{feff}{}"),
            "json.decoder.JSONDecodeError: Unexpected UTF-8 BOM (decode using utf-8-sig): line 1 column 1 (char 0)"
        );
        assert_eq!(
            err("{}\n x"),
            "json.decoder.JSONDecodeError: Extra data: line 2 column 2 (char 4)"
        );
        assert_eq!(
            err(""),
            "json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0)"
        );
    }

    #[test]
    fn reads_what_python_reads() {
        let v = loads(&ps(
            "[NaN, -Infinity, 1e400, 123456789012345678901234567890, \"\\ud800\"]",
        ))
        .unwrap();
        assert_eq!(
            v.repr(),
            "[nan, -inf, inf, 123456789012345678901234567890, '\\ud800']"
        );
    }

    #[test]
    fn nests_as_deep_as_python() {
        // As main does, on a stack big enough for Python's depth.
        std::thread::Builder::new()
            .stack_size(1 << 30)
            .spawn(|| {
                let deep = format!("{}{}", "[".repeat(MAX_DEPTH), "]".repeat(MAX_DEPTH));
                assert!(loads(&ps(&deep)).is_ok());
                let deeper = format!("[{}]", deep);
                assert_eq!(
                    loads(&ps(&deeper)).unwrap_err().msg,
                    ps("maximum recursion depth exceeded while decoding a JSON array from a unicode string")
                );
            })
            .unwrap()
            .join()
            .unwrap();
    }

    /// On the JSON both accept, this reader and serde_json agree (serde_json
    /// standing in for no Python, only as an independent JSON reader).
    #[test]
    fn agrees_with_serde_json() {
        fn same(ours: &Value, theirs: &serde_json::Value) -> bool {
            match (ours, theirs) {
                (Value::Null, serde_json::Value::Null) => true,
                (Value::Bool(a), serde_json::Value::Bool(b)) => a == b,
                (Value::Int(a), serde_json::Value::Number(n)) => n.to_string() == a.to_string_py(),
                (Value::Float(a), serde_json::Value::Number(n)) => n.as_f64() == Some(*a),
                (Value::Str(a), serde_json::Value::String(b)) => *a == pystr::ps(b),
                (Value::List(a), serde_json::Value::Array(b)) => {
                    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(x, y))
                }
                (Value::Dict(a), serde_json::Value::Object(b)) => {
                    a.items().len() == b.len()
                        && a.items().iter().all(|(k, v)| {
                            b.get(&pystr::backslashreplace(k))
                                .is_some_and(|w| same(v, w))
                        })
                }
                _ => false,
            }
        }
        let tokens = include_str!("../../../web/src/tokens.json");
        for doc in [
            tokens,
            "{\"a\": [1, -2, 0.5, 1e3, true, false, null, \"\\u00e9\\n\\\"\"]}",
            " [ ] ",
            "{\"k\": {\"$value\": \"#ffffff\"}}",
            "\"\\ud83d\\ude00\"",
        ] {
            let ours = loads(&ps(doc)).unwrap();
            let theirs: serde_json::Value = serde_json::from_str(doc).unwrap();
            assert!(same(&ours, &theirs), "{}", doc);
        }
    }
}
