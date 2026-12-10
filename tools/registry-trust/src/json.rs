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

//! JSON as Python 3.12's `json` module reads and writes it: values keep
//! their key order (a repeated key keeps its first place and its last
//! value), and text that is not JSON is reported with the C decoder's
//! message at the same line, column and character, because the tool prints
//! it. Also the Python view of a value: its truthiness, `str()` and `repr()`.

use std::collections::HashMap;

use vitruvian_pycompat::json as pyjson;

use crate::py;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dict {
    entries: Vec<(String, Value)>,
    index: HashMap<String, usize>,
}

impl Dict {
    pub fn new() -> Dict {
        Dict::default()
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.index.get(key).map(|&i| &self.entries[i].1)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        match self.index.get(key) {
            Some(&i) => Some(&mut self.entries[i].1),
            None => None,
        }
    }

    pub fn contains(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }

    /// `d[key] = value`: a key already there keeps its place.
    pub fn insert(&mut self, key: String, value: Value) {
        if let Some(&i) = self.index.get(&key) {
            self.entries[i].1 = value;
        } else {
            self.index.insert(key.clone(), self.entries.len());
            self.entries.push((key, value));
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.entries.iter().map(|entry| (&entry.0, &entry.1))
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.entries.iter().map(|(k, _)| k)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Value {
    #[default]
    Null,
    Bool(bool),
    /// An integer, as its decimal digits: Python's are unbounded.
    Int(String),
    Float(f64),
    Str(String),
    List(Vec<Value>),
    Dict(Dict),
    /// A TOML date or time: its `str()`, and its type's name
    /// (`datetime.datetime`, `datetime.date` or `datetime.time`).
    Date(String, &'static str),
}

impl Value {
    /// `value.get(key)` when the value is a dict; None otherwise.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Dict(d) => d.get(key),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_dict(&self) -> Option<&Dict> {
        match self {
            Value::Dict(d) => Some(d),
            _ => None,
        }
    }

    /// `bool(value)`.
    pub fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Int(digits) => digits.trim_start_matches('-').trim_start_matches('0') != "",
            Value::Float(f) => *f != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::List(l) => !l.is_empty(),
            Value::Dict(d) => !d.is_empty(),
            Value::Date(..) => true,
        }
    }

    /// `str(value)`.
    pub fn py_str(&self) -> String {
        match self {
            Value::Str(s) => s.clone(),
            other => other.py_repr(),
        }
    }

    /// `repr(value)`.
    pub fn py_repr(&self) -> String {
        match self {
            Value::Null => "None".into(),
            Value::Bool(true) => "True".into(),
            Value::Bool(false) => "False".into(),
            Value::Int(digits) => digits.clone(),
            Value::Float(f) => py::repr_float(*f),
            Value::Str(s) => py::repr_str(s),
            Value::Date(s, _) => s.clone(),
            Value::List(items) => {
                let inner: Vec<String> = items.iter().map(Value::py_repr).collect();
                format!("[{}]", inner.join(", "))
            }
            Value::Dict(d) => {
                let inner: Vec<String> = d
                    .iter()
                    .map(|(k, v)| format!("{}: {}", py::repr_str(k), v.py_repr()))
                    .collect();
                format!("{{{}}}", inner.join(", "))
            }
        }
    }
}

/// What `json.loads` raised: `str(error)` in .0. A JSONDecodeError unless
/// `decode` says the bytes were not UTF-8 (a UnicodeDecodeError).
#[derive(Debug, Clone, PartialEq)]
pub struct JsonError(pub String, pub bool);

impl JsonError {
    /// The exception's name as a traceback's last line shows it.
    pub fn class(&self) -> &'static str {
        if self.1 {
            "UnicodeDecodeError"
        } else if self.0.starts_with("maximum recursion") {
            "RecursionError"
        } else {
            "json.decoder.JSONDecodeError"
        }
    }

    pub fn crash(&self) -> Crash {
        Crash(format!("{}: {}", self.class(), self.0))
    }
}

impl std::fmt::Display for JsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Builds this module's `Value` from a parsed document.
struct ToValue;

impl pyjson::JsonBuilder<String> for ToValue {
    type Out = Value;
    fn null(&mut self) -> Value {
        Value::Null
    }
    fn bool(&mut self, b: bool) -> Value {
        Value::Bool(b)
    }
    fn int(&mut self, text: &str) -> Value {
        Value::Int(if text == "-0" { "0" } else { text }.to_string())
    }
    fn float(&mut self, f: f64) -> Value {
        Value::Float(f)
    }
    fn str(&mut self, s: String) -> Value {
        Value::Str(s)
    }
    fn arr(&mut self, items: Vec<Value>) -> Value {
        Value::List(items)
    }
    fn obj(&mut self, entries: Vec<(String, Value)>) -> Value {
        let mut dict = Dict::new();
        for (key, value) in entries {
            dict.insert(key, value);
        }
        Value::Dict(dict)
    }
}

/// The port has always stopped at 2,000 nested containers, with this message.
const MAX_DEPTH: usize = 2000;
const RECURSION: &str = "maximum recursion depth exceeded while decoding a JSON document";

/// `json.loads(text)` for a `str`. A lone surrogate escape reads as U+FFFD.
pub fn loads(text: &str) -> Result<Value, JsonError> {
    let opts = pyjson::LoadOptions {
        max_depth: Some(MAX_DEPTH),
    };
    match pyjson::loads_with(text, &opts) {
        Ok(value) => Ok(value.convert(&mut ToValue)),
        Err(e) if e.kind() == pyjson::JsonErrorKind::Recursion => {
            Err(JsonError(RECURSION.to_string(), false))
        }
        Err(e) => Err(JsonError(e.python_str(), false)),
    }
}

/// `json.loads(body)` for `bytes`: a UTF-8 BOM is dropped, and bytes that
/// are not UTF-8 are the codec's error.
pub fn loads_bytes(body: &[u8]) -> Result<Value, JsonError> {
    let body = body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(body);
    if let Some(message) = py::utf8_error(body) {
        return Err(JsonError(message, true));
    }
    loads(std::str::from_utf8(body).unwrap())
}

// --- what Python does with a value, crashes included ---------------------------

/// An exception the scripts do not catch: the last line of its traceback,
/// `AttributeError: 'list' object has no attribute 'get'`. The port stops
/// where the script would, with exit 1, and prints that line.
#[derive(Debug, Clone, PartialEq)]
pub struct Crash(pub String);

impl Crash {
    pub fn new(class: &str, message: impl std::fmt::Display) -> Crash {
        Crash(format!("{class}: {message}"))
    }

    /// What Python prints for it. The frames are Python's own, which the
    /// port cannot have, so only the first and last lines are written.
    pub fn traceback(&self) -> String {
        format!("Traceback (most recent call last):\n{}\n", self.0)
    }
}

impl Value {
    /// `type(value)`'s tp_name, as Python's messages name it.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "NoneType",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Str(_) => "str",
            Value::List(_) => "list",
            Value::Dict(_) => "dict",
            Value::Date(_, kind) => kind,
        }
    }

    pub fn no_attribute(&self, attr: &str) -> Crash {
        Crash::new(
            "AttributeError",
            format!("'{}' object has no attribute '{attr}'", self.type_name()),
        )
    }

    /// `value.get(key)`: a dict's, or the AttributeError anything else raises.
    pub fn pget(&self, key: &str) -> Result<Option<&Value>, Crash> {
        match self {
            Value::Dict(d) => Ok(d.get(key)),
            other => Err(other.no_attribute("get")),
        }
    }

    /// `value[key]` with a str key.
    pub fn index(&self, key: &str) -> Result<&Value, Crash> {
        match self {
            Value::Dict(d) => d
                .get(key)
                .ok_or_else(|| Crash::new("KeyError", py::repr_str(key))),
            Value::List(_) => Err(Crash::new(
                "TypeError",
                "list indices must be integers or slices, not str",
            )),
            Value::Str(_) => Err(Crash::new(
                "TypeError",
                "string indices must be integers, not 'str'",
            )),
            other => Err(Crash::new(
                "TypeError",
                format!("'{}' object is not subscriptable", other.type_name()),
            )),
        }
    }

    /// `value.items()`.
    pub fn items(&self) -> Result<Vec<(&String, &Value)>, Crash> {
        match self {
            Value::Dict(d) => Ok(d.iter().collect()),
            other => Err(other.no_attribute("items")),
        }
    }

    /// `for x in value`: a list's items, a dict's keys, a str's characters.
    pub fn iterate(&self) -> Result<Vec<Value>, Crash> {
        match self {
            Value::List(items) => Ok(items.clone()),
            Value::Dict(d) => Ok(d.keys().map(|k| Value::Str(k.clone())).collect()),
            Value::Str(text) => Ok(text.chars().map(|c| Value::Str(c.to_string())).collect()),
            other => Err(Crash::new(
                "TypeError",
                format!("'{}' object is not iterable", other.type_name()),
            )),
        }
    }

    /// The str a str method is called on, or the AttributeError.
    pub fn str_for(&self, method: &str) -> Result<&str, Crash> {
        match self {
            Value::Str(text) => Ok(text),
            other => Err(other.no_attribute(method)),
        }
    }
}

/// `value or {}`.
pub fn or_empty(value: Option<&Value>) -> Value {
    match value {
        Some(v) if v.truthy() => v.clone(),
        _ => Value::Dict(Dict::new()),
    }
}

/// `value.get(key, default)` with the default taken when the key is absent.
pub fn get_or(value: &Value, key: &str, default: Value) -> Result<Value, Crash> {
    Ok(value.pget(key)?.cloned().unwrap_or(default))
}

// --- writing --------------------------------------------------------------------

/// A string as `json.dumps` writes it, with `ensure_ascii`.
pub fn quote(s: &str) -> String {
    pyjson::quote(s, true)
}

fn scalar(value: &Value) -> Option<String> {
    Some(match value {
        Value::Null => "null".into(),
        Value::Bool(true) => "true".into(),
        Value::Bool(false) => "false".into(),
        Value::Int(digits) => digits.clone(),
        Value::Float(f) if f.is_nan() => "NaN".into(),
        Value::Float(f) if f.is_infinite() => {
            if *f > 0.0 {
                "Infinity".into()
            } else {
                "-Infinity".into()
            }
        }
        Value::Float(f) => py::repr_float(*f),
        Value::Str(s) | Value::Date(s, _) => quote(s),
        _ => return None,
    })
}

/// `json.dumps(value)`: separators `", "` and `": "`, on one line.
pub fn dumps(value: &Value) -> String {
    if let Some(text) = scalar(value) {
        return text;
    }
    match value {
        Value::List(items) => {
            let inner: Vec<String> = items.iter().map(dumps).collect();
            format!("[{}]", inner.join(", "))
        }
        Value::Dict(d) => {
            let inner: Vec<String> = d
                .iter()
                .map(|(k, v)| format!("{}: {}", quote(k), dumps(v)))
                .collect();
            format!("{{{}}}", inner.join(", "))
        }
        _ => unreachable!(),
    }
}

/// `json.dump(value, out, indent=indent)`.
pub fn dumps_indented(value: &Value, indent: usize) -> String {
    fn walk(value: &Value, indent: usize, level: usize, out: &mut String) {
        if let Some(text) = scalar(value) {
            out.push_str(&text);
            return;
        }
        let inner = " ".repeat(indent * (level + 1));
        let outer = " ".repeat(indent * level);
        match value {
            Value::List(items) if items.is_empty() => out.push_str("[]"),
            Value::Dict(d) if d.is_empty() => out.push_str("{}"),
            Value::List(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    out.push_str(if i == 0 { "\n" } else { ",\n" });
                    out.push_str(&inner);
                    walk(item, indent, level + 1, out);
                }
                out.push('\n');
                out.push_str(&outer);
                out.push(']');
            }
            Value::Dict(d) => {
                out.push('{');
                for (i, (k, v)) in d.iter().enumerate() {
                    out.push_str(if i == 0 { "\n" } else { ",\n" });
                    out.push_str(&inner);
                    out.push_str(&quote(k));
                    out.push_str(": ");
                    walk(v, indent, level + 1, out);
                }
                out.push('\n');
                out.push_str(&outer);
                out.push('}');
            }
            _ => unreachable!(),
        }
    }
    let mut out = String::new();
    walk(value, indent, 0, &mut out);
    out
}

/// A dict from pairs, for building values by hand.
pub fn dict<K: Into<String>>(pairs: impl IntoIterator<Item = (K, Value)>) -> Value {
    let mut d = Dict::new();
    for (k, v) in pairs {
        d.insert(k.into(), v);
    }
    Value::Dict(d)
}

pub fn s(text: &str) -> Value {
    Value::Str(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(text: &str) -> String {
        loads(text).unwrap_err().0
    }

    #[test]
    fn values_keep_their_order_and_a_repeated_key_its_place() {
        let v = loads(r#"{"b": 1, "a": [true, null, 2.5, "x"], "b": 3}"#).unwrap();
        let d = v.as_dict().unwrap();
        assert_eq!(d.keys().cloned().collect::<Vec<_>>(), ["b", "a"]);
        assert_eq!(d.get("b"), Some(&Value::Int("3".into())));
        assert_eq!(v.get("a").unwrap().py_repr(), "[True, None, 2.5, 'x']");
    }

    #[test]
    fn escapes_and_surrogate_pairs_decode() {
        let v = loads(r#""a\n\u00e9\ud83d\ude00\/""#).unwrap();
        assert_eq!(v, Value::Str("a\né😀/".into()));
    }

    #[test]
    fn errors_name_python_s_message_and_place() {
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
            err("{\"a\": 1,}"),
            "Expecting property name enclosed in double quotes: line 1 column 9 (char 8)"
        );
        assert_eq!(err("[1,]"), "Expecting value: line 1 column 4 (char 3)");
        assert_eq!(
            err("[1 2]"),
            "Expecting ',' delimiter: line 1 column 4 (char 3)"
        );
        assert_eq!(err("{}\n x"), "Extra data: line 2 column 2 (char 4)");
        assert_eq!(
            err("\"abc"),
            "Unterminated string starting at: line 1 column 1 (char 0)"
        );
        assert_eq!(
            err("\"a\u{1}\""),
            "Invalid control character at: line 1 column 3 (char 2)"
        );
        assert_eq!(err("\"\\x\""), "Invalid \\escape: line 1 column 2 (char 1)");
        assert_eq!(
            err("\"\\u12\""),
            "Invalid \\uXXXX escape: line 1 column 3 (char 2)"
        );
        assert_eq!(
            err("\u{feff}{}"),
            "Unexpected UTF-8 BOM (decode using utf-8-sig): line 1 column 1 (char 0)"
        );
        assert_eq!(err("01"), "Extra data: line 1 column 2 (char 1)");
        assert_eq!(err("-"), "Expecting value: line 1 column 1 (char 0)");
    }

    #[test]
    fn bytes_drop_a_bom_and_report_bad_utf8() {
        assert_eq!(loads_bytes(b"\xef\xbb\xbf{}").unwrap(), dict::<String>([]));
        assert!(loads_bytes(b"\xff")
            .unwrap_err()
            .0
            .contains("invalid start byte"));
    }

    #[test]
    fn dumping_is_python_s_json_dump() {
        let v = dict([
            ("a", s("é\"")),
            ("b", Value::List(vec![])),
            ("c", Value::Null),
        ]);
        assert_eq!(dumps(&v), r#"{"a": "\u00e9\"", "b": [], "c": null}"#);
        let list = Value::List(vec![dict([("x", s("1"))])]);
        assert_eq!(dumps_indented(&list, 2), "[\n  {\n    \"x\": \"1\"\n  }\n]");
        assert_eq!(dumps_indented(&Value::List(vec![]), 2), "[]");
        assert_eq!(quote("😀"), "\"\\ud83d\\ude00\"");
    }

    #[test]
    fn truthiness_is_python_s() {
        assert!(!Value::Int("0".into()).truthy());
        assert!(Value::Int("-1".into()).truthy());
        assert!(!s("").truthy());
        assert!(!Value::List(vec![]).truthy());
        assert!(Value::Bool(true).truthy());
    }
}
