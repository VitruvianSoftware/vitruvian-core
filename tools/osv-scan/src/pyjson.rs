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

//! JSON as `python3 -c 'json.load(...)'` snippets see it, backed by
//! `vitruvian_pycompat` (std-only, so `//tools/osv-scan` compiles with
//! `rustc` alone).

pub use vitruvian_pycompat::pystr::{repr_float as float_repr, repr_str as str_repr};

/// A JSON value with Python's semantics.
#[derive(Clone, Debug, PartialEq)]
pub enum Py {
    None,
    Bool(bool),
    Int(i128),
    Float(f64),
    Str(String),
    List(Vec<Py>),
    /// Insertion-ordered, keys unique.
    Dict(Vec<(String, Py)>),
}

impl Py {
    /// `d.get(key)` on a dict; `None` for a missing key or a non-dict.
    pub fn get(&self, key: &str) -> Option<&Py> {
        match self {
            Py::Dict(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn is_dict(&self) -> bool {
        matches!(self, Py::Dict(_))
    }

    /// Python truthiness: `bool(value)`.
    pub fn truthy(&self) -> bool {
        match self {
            Py::None => false,
            Py::Bool(b) => *b,
            Py::Int(i) => *i != 0,
            Py::Float(f) => *f != 0.0,
            Py::Str(s) => !s.is_empty(),
            Py::List(v) => !v.is_empty(),
            Py::Dict(v) => !v.is_empty(),
        }
    }

    /// Python `str(value)`.
    pub fn py_str(&self) -> String {
        match self {
            Py::Str(s) => s.clone(),
            other => other.py_repr(),
        }
    }

    /// Python `repr(value)`.
    pub fn py_repr(&self) -> String {
        match self {
            Py::None => "None".to_string(),
            Py::Bool(true) => "True".to_string(),
            Py::Bool(false) => "False".to_string(),
            Py::Int(i) => i.to_string(),
            Py::Float(f) => float_repr(*f),
            Py::Str(s) => str_repr(s),
            Py::List(v) => {
                let parts: Vec<String> = v.iter().map(Py::py_repr).collect();
                format!("[{}]", parts.join(", "))
            }
            Py::Dict(items) => {
                let parts: Vec<String> = items
                    .iter()
                    .map(|(k, v)| format!("{}: {}", str_repr(k), v.py_repr()))
                    .collect();
                format!("{{{}}}", parts.join(", "))
            }
        }
    }
}

fn from_value(mut v: vitruvian_pycompat::json::Value) -> Result<Py, String> {
    use vitruvian_pycompat::json::Value;
    match &mut v {
        Value::Null => Ok(Py::None),
        Value::Bool(b) => Ok(Py::Bool(*b)),
        Value::Int(s) => {
            if s == "-0" {
                return Ok(Py::Float(-0.0));
            }
            if s.starts_with('-') {
                if let Ok(i) = s.parse::<i64>() {
                    return Ok(Py::Int(i as i128));
                }
            } else if let Ok(u) = s.parse::<u64>() {
                return Ok(Py::Int(u as i128));
            }
            let f: f64 = s.parse().map_err(|_| "invalid float".to_string())?;
            if !f.is_finite() {
                return Err("number out of range".to_string());
            }
            Ok(Py::Float(f))
        }
        Value::Float(f) => {
            if !f.is_finite() {
                return Err("non-finite float".to_string());
            }
            Ok(Py::Float(*f))
        }
        Value::Str(s) => Ok(Py::Str(std::mem::take(s))),
        Value::Arr(items) => std::mem::take(items)
            .into_iter()
            .map(from_value)
            .collect::<Result<Vec<_>, _>>()
            .map(Py::List),
        Value::Obj(pairs) => std::mem::take(pairs)
            .into_iter()
            .map(|(k, v)| Ok((k, from_value(v)?)))
            .collect::<Result<Vec<_>, String>>()
            .map(Py::Dict),
    }
}

/// `json.loads(text)`.
pub fn loads(text: &str) -> Result<Py, String> {
    let opts = vitruvian_pycompat::json::LoadOptions {
        max_depth: Some(128),
    };
    let v = vitruvian_pycompat::json::loads_with(text, &opts).map_err(|e| e.python_str())?;
    from_value(v)
}

/// `json.load(open(path))`: read, decode as UTF-8, parse.
pub fn load_file(path: &std::path::Path) -> Result<Py, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    loads(&text)
}

/// The traceback `python3 -c` prints when `open(path)` on line `line` of the
/// snippet fails, e.g. `FileNotFoundError: [Errno 2] No such file or
/// directory: 'x'`.
pub fn open_error_traceback(e: &std::io::Error, path: &str, line: u32) -> String {
    format!(
        "Traceback (most recent call last):\n  File \"<string>\", line {}, in <module>\n{}: {}\n",
        line,
        vitruvian_pycompat::pyerr::os_error_class(e),
        vitruvian_pycompat::pyerr::os_error_message(e, Some(path)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_print_like_python() {
        let cases = [
            (1.0, "1.0"),
            (0.1, "0.1"),
            (1e16, "1e+16"),
            (1e15, "1000000000000000.0"),
            (1.5e-7, "1.5e-07"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (-2.5, "-2.5"),
            (123.456, "123.456"),
            (1.2345e20, "1.2345e+20"),
            (1e100, "1e+100"),
        ];
        for (f, want) in cases {
            assert_eq!(float_repr(f), want, "{f}");
        }
    }

    #[test]
    fn str_repr_matches_python() {
        assert_eq!(str_repr("a"), "'a'");
        assert_eq!(str_repr("it's"), "\"it's\"");
        assert_eq!(str_repr("a'b\"c"), "'a\\'b\"c'");
        assert_eq!(str_repr("x\ny\t\u{1}"), "'x\\ny\\t\\x01'");
        assert_eq!(str_repr("é"), "'é'");
    }

    #[test]
    fn values_print_like_python() {
        let v = loads(r#"{"b":[1,"x",null,true],"a":{"k":1.0},"b":false}"#).unwrap();
        // duplicate "b": first position, last value
        assert_eq!(v.py_str(), "{'b': False, 'a': {'k': 1.0}}");
        assert_eq!(loads("1e2").unwrap().py_str(), "100.0");
        assert_eq!(loads("12").unwrap().py_str(), "12");
        assert!(loads("{} x").is_err());
        assert!(loads("NaN").is_err());
    }

    #[test]
    fn truthiness() {
        for (j, want) in [
            ("0", false),
            ("1", true),
            ("0.0", false),
            ("\"\"", false),
            ("\"false\"", true),
            ("[]", false),
            ("{}", false),
            ("null", false),
            ("[0]", true),
        ] {
            assert_eq!(loads(j).unwrap().truthy(), want, "{j}");
        }
    }
}
