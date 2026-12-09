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

//! Python's `json` module, as adb_connect.py uses it, backed by
//! `vitruvian_pycompat::json`.

use crate::py::{Dict, Val};
use vitruvian_pycompat::json::{dumps_with, normalize_int, DumpOptions, Value};

/// A `json.JSONDecodeError`, already rendered like `str(err)`.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodeError(pub String);

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn from_value(mut v: Value) -> Val {
    match &mut v {
        Value::Null => Val::None,
        Value::Bool(b) => Val::Bool(*b),
        Value::Int(s) => Val::Int(normalize_int(s)),
        Value::Float(f) => Val::Float(*f),
        Value::Str(s) => Val::Str(std::mem::take(s)),
        Value::Arr(items) => Val::List(std::mem::take(items).into_iter().map(from_value).collect()),
        Value::Obj(pairs) => Val::Dict(Dict(
            std::mem::take(pairs)
                .into_iter()
                .map(|(k, v)| (k, from_value(v)))
                .collect(),
        )),
    }
}

fn to_value(v: &Val) -> Value {
    match v {
        Val::None => Value::Null,
        Val::Bool(b) => Value::Bool(*b),
        Val::Int(s) => Value::Int(s.clone()),
        Val::Float(f) => Value::Float(*f),
        Val::Str(s) => Value::Str(s.clone()),
        Val::List(items) => Value::Arr(items.iter().map(to_value).collect()),
        Val::Dict(d) => Value::Obj(d.0.iter().map(|(k, v)| (k.clone(), to_value(v))).collect()),
    }
}

/// `json.loads(text)`.
pub fn loads(text: &str) -> Result<Val, DecodeError> {
    vitruvian_pycompat::json::loads(text)
        .map(from_value)
        .map_err(|e| DecodeError(e.python_str()))
}

/// `json.dumps(v)` (`indent=None`) or `json.dumps(v, indent=n)`.
pub fn dumps(v: &Val, indent: Option<usize>) -> String {
    dumps_with(
        &to_value(v),
        &DumpOptions {
            indent,
            ensure_ascii: true,
            ..DumpOptions::default()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::py::{int, s};

    fn err(text: &str) -> String {
        loads(text).unwrap_err().0
    }

    #[test]
    fn loads_keeps_order_and_types() {
        let v = loads(r#"{"b": 1, "a": [true, null, 1.5, "x\u00e9"], "b": 2}"#).unwrap();
        let d = v.as_dict().unwrap();
        let keys: Vec<&str> = d.0.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, vec!["b", "a"]);
        assert_eq!(d.get("b"), Some(&int(2)));
        assert_eq!(
            d.get("a"),
            Some(&Val::List(vec![
                Val::Bool(true),
                Val::None,
                Val::Float(1.5),
                s("xé")
            ]))
        );
        assert_eq!(
            loads("123456789012345678901234567890").unwrap(),
            Val::Int("123456789012345678901234567890".into())
        );
        assert!(matches!(loads("NaN").unwrap(), Val::Float(f) if f.is_nan()));
        assert_eq!(loads("\"\\ud83d\\ude00\"").unwrap(), s("😀"));
        assert_eq!(loads("-0").unwrap(), int(0));
    }

    #[test]
    fn loads_errors_match_cpython() {
        assert_eq!(err(""), "Expecting value: line 1 column 1 (char 0)");
        assert_eq!(
            err("{"),
            "Expecting property name enclosed in double quotes: line 1 column 2 (char 1)"
        );
        assert_eq!(
            err("{\"a\" 1}"),
            "Expecting ':' delimiter: line 1 column 6 (char 5)"
        );
        assert_eq!(
            err("{\"a\": 1 \"b\"}"),
            "Expecting ',' delimiter: line 1 column 9 (char 8)"
        );
        assert_eq!(err("[1,]"), "Expecting value: line 1 column 4 (char 3)");
        assert_eq!(
            err("{\"a\": 1,}"),
            "Expecting property name enclosed in double quotes: line 1 column 9 (char 8)"
        );
        assert_eq!(
            err("\"abc"),
            "Unterminated string starting at: line 1 column 1 (char 0)"
        );
        assert_eq!(
            err("\"a\\x\""),
            "Invalid \\escape: line 1 column 3 (char 2)"
        );
        assert_eq!(
            err("\"\\u12\""),
            "Invalid \\uXXXX escape: line 1 column 3 (char 2)"
        );
        assert_eq!(
            err("\"\\ud800\\uzzzz\""),
            "Invalid \\uXXXX escape: line 1 column 9 (char 8)"
        );
        assert_eq!(
            err("[1 2]"),
            "Expecting ',' delimiter: line 1 column 4 (char 3)"
        );
        assert_eq!(err("-"), "Expecting value: line 1 column 1 (char 0)");
        assert_eq!(
            err("\"a\tb\""),
            "Invalid control character at: line 1 column 3 (char 2)"
        );
        assert_eq!(err("{}\n x"), "Extra data: line 2 column 2 (char 4)");
        assert_eq!(err("01"), "Extra data: line 1 column 2 (char 1)");
        assert_eq!(
            err("\u{feff}{}"),
            "Unexpected UTF-8 BOM (decode using utf-8-sig): line 1 column 1 (char 0)"
        );
    }

    #[test]
    fn dumps_matches_python() {
        let mut d = Dict::new();
        d.set("success", Val::Bool(false));
        d.set("error", s("caf\u{e9} \"q\" \u{1f600}\n"));
        d.set("results", Val::List(vec![]));
        let v = Val::Dict(d);
        assert_eq!(
            dumps(&v, None),
            r#"{"success": false, "error": "caf\u00e9 \"q\" \ud83d\ude00\n", "results": []}"#
        );
        let mut inner = Dict::new();
        inner.set("port", int(5555));
        inner.set("aliases", Val::List(vec![s("tv"), s("sony")]));
        inner.set("empty", Val::Dict(Dict::new()));
        assert_eq!(
            dumps(&Val::Dict(inner), Some(2)),
            "{\n  \"port\": 5555,\n  \"aliases\": [\n    \"tv\",\n    \"sony\"\n  ],\n  \"empty\": {}\n}"
        );
        assert_eq!(dumps(&Val::Float(f64::NEG_INFINITY), None), "-Infinity");
        assert_eq!(dumps(&s("\u{7f}"), None), "\"\\u007f\"");
    }
}
