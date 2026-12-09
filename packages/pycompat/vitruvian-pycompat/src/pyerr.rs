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

//! Where the Python script would die with an uncaught exception, the port
//! stops the same way: a traceback header, the exception's class and
//! message, exit 1. Only the last line can match Python's, since the port
//! has no Python frames to show.

use crate::json::Value;
use crate::pystr;

#[derive(Debug, Clone, PartialEq)]
pub struct Crash {
    pub class: String,
    pub msg: String,
}

impl Crash {
    pub fn new(class: &str, msg: impl Into<String>) -> Crash {
        Crash {
            class: class.into(),
            msg: msg.into(),
        }
    }

    /// The traceback Python prints for this exception.
    pub fn traceback(&self) -> String {
        let tail = if self.msg.is_empty() {
            self.class.clone()
        } else {
            format!("{}: {}", self.class, self.msg)
        };
        format!(
            "Traceback (most recent call last):\n  File \"<rust port>\", line 0, in <module>\n{}\n",
            tail
        )
    }

    pub fn attribute(v: &Value, attr: &str) -> Crash {
        Crash::new(
            "AttributeError",
            format!("'{}' object has no attribute '{}'", v.type_name(), attr),
        )
    }

    /// Whether `except ValueError` catches it.
    pub fn is_value_error(&self) -> bool {
        matches!(
            self.class.as_str(),
            "ValueError"
                | "json.decoder.JSONDecodeError"
                | "UnicodeDecodeError"
                | "UnicodeEncodeError"
        )
    }

    /// Hashing a list or a dict, to key a dict or test a set.
    pub fn unhashable(v: &Value) -> Crash {
        Crash::new("TypeError", format!("unhashable type: '{}'", v.type_name()))
    }

    /// `d[key]` with no such key.
    pub fn key_error(key: &str) -> Crash {
        Crash::new("KeyError", pystr::repr_str(key))
    }

    /// `x[...]` on a value that cannot be subscripted that way.
    pub fn not_subscriptable(v: &Value) -> Crash {
        Crash::new(
            "TypeError",
            format!("'{}' object is not subscriptable", v.type_name()),
        )
    }

    pub fn not_iterable(v: &Value) -> Crash {
        Crash::new(
            "TypeError",
            format!("'{}' object is not iterable", v.type_name()),
        )
    }

    /// `raise SystemExit(message)`: the message on stderr, status 1.
    pub fn system_exit(msg: impl Into<String>) -> Crash {
        Crash::new("SystemExit", msg)
    }

    /// An exception written as `Class: message`.
    pub fn from_text(text: &str) -> Crash {
        match text.split_once(": ") {
            Some((class, msg)) if !class.contains(' ') => Crash::new(class, msg),
            _ => Crash::new("Exception", text),
        }
    }

    /// An OSError from the operating system, named the way Python names it.
    pub fn os(err: &std::io::Error, filename: Option<&str>) -> Crash {
        Crash::new(os_error_class(err), os_error_message(err, filename))
    }
}

impl std::fmt::Display for Crash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.class, self.msg)
    }
}

/// The OSError subclass Python raises for an `std::io::Error`.
pub fn os_error_class(err: &std::io::Error) -> &'static str {
    match err.kind() {
        std::io::ErrorKind::NotFound => "FileNotFoundError",
        std::io::ErrorKind::PermissionDenied => "PermissionError",
        std::io::ErrorKind::AlreadyExists => "FileExistsError",
        _ => match err.raw_os_error() {
            Some(1 | 13) => "PermissionError",
            Some(2) => "FileNotFoundError",
            Some(4) => "InterruptedError",
            Some(17) => "FileExistsError",
            Some(20) => "NotADirectoryError",
            Some(21) => "IsADirectoryError",
            _ => "OSError",
        },
    }
}

/// `str(OSError)`: `[Errno N] text` or `[Errno N] text: 'filename'`.
pub fn os_error_message(err: &std::io::Error, filename: Option<&str>) -> String {
    let code = err.raw_os_error().unwrap_or(0);
    let text = err.to_string();
    let text = match text.rfind(" (os error ") {
        Some(i) => text[..i].to_string(),
        None => text,
    };
    match filename {
        Some(f) => format!("[Errno {}] {}: {}", code, text, pystr::repr_str(f)),
        None => format!("[Errno {}] {}", code, text),
    }
}

/// `v.get(key)` returning a borrowed reference, or AttributeError when `v` is not a dict.
pub fn get_ref<'a>(v: &'a Value, key: &str) -> Result<Option<&'a Value>, Crash> {
    if !v.is_obj() {
        return Err(Crash::attribute(v, "get"));
    }
    Ok(v.get(key))
}

/// `d.get(key, default)`, which needs `d` to be a dict.
pub fn get_or(v: &Value, key: &str, default: Value) -> Result<Value, Crash> {
    Ok(get_ref(v, key)?.cloned().unwrap_or(default))
}

/// `v[key]` with a str key, returning a borrowed reference.
pub fn index_ref<'a>(v: &'a Value, key: &str) -> Result<&'a Value, Crash> {
    match v {
        Value::Obj(_) => v.get(key).ok_or_else(|| Crash::key_error(key)),
        Value::Arr(_) => Err(Crash::new(
            "TypeError",
            "list indices must be integers or slices, not str",
        )),
        Value::Str(_) => Err(Crash::new(
            "TypeError",
            "string indices must be integers, not 'str'",
        )),
        other => Err(Crash::not_subscriptable(other)),
    }
}

/// `v.items()`: only a dict has it.
pub fn items<'a>(v: &'a Value) -> Result<&'a Vec<(String, Value)>, Crash> {
    match v {
        Value::Obj(items) => Ok(items),
        other => Err(Crash::attribute(other, "items")),
    }
}

/// `hash(v)` for a set or dict lookup: only lists and dicts refuse.
pub fn hashable(v: &Value) -> Result<(), Crash> {
    match v {
        Value::Arr(_) | Value::Obj(_) => Err(Crash::unhashable(v)),
        _ => Ok(()),
    }
}

/// A str for a str method call, or the AttributeError a non-str raises.
pub fn as_str<'a>(v: &'a Value, method: &str) -> Result<&'a str, Crash> {
    match v {
        Value::Str(s) => Ok(s),
        other => Err(Crash::attribute(other, method)),
    }
}

/// `needle in container`.
pub fn contains(container: &Value, needle: &str) -> Result<bool, Crash> {
    match container {
        Value::Str(s) => Ok(s.contains(needle)),
        Value::Arr(items) => Ok(items
            .iter()
            .any(|v| matches!(v, Value::Str(s) if s == needle))),
        Value::Obj(items) => Ok(items.iter().any(|(k, _)| k == needle)),
        other => Err(Crash::new(
            "TypeError",
            format!("argument of type '{}' is not iterable", other.type_name()),
        )),
    }
}

/// `for x in value`.
pub fn iterate(v: &Value) -> Result<Vec<Value>, Crash> {
    match v {
        Value::Arr(items) => Ok(items.clone()),
        Value::Obj(items) => Ok(crate::json::dedup(items)
            .into_iter()
            .map(|(k, _)| Value::Str(k))
            .collect()),
        Value::Str(s) => Ok(s.chars().map(|c| Value::Str(c.to_string())).collect()),
        other => Err(Crash::new(
            "TypeError",
            format!("'{}' object is not iterable", other.type_name()),
        )),
    }
}

/// `v[key]` with a str key. A missing key is the KeyError the script
/// catches (or not); anything but a dict is a TypeError.
pub fn index(v: &Value, key: &str) -> Result<Value, Crash> {
    index_ref(v, key).cloned()
}

/// `len(v)`.
pub fn len(v: &Value) -> Result<usize, Crash> {
    match v {
        Value::Arr(items) => Ok(items.len()),
        Value::Obj(items) => Ok(crate::json::dedup(items).len()),
        Value::Str(s) => Ok(s.chars().count()),
        other => Err(Crash::new(
            "TypeError",
            format!("object of type '{}' has no len()", other.type_name()),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::loads;

    #[test]
    fn traceback_and_attribute_match_cpython() {
        let c = Crash::new("KeyError", pystr::repr_str("x"));
        assert_eq!(
            c.traceback(),
            "Traceback (most recent call last):\n  File \"<rust port>\", line 0, in <module>\nKeyError: 'x'\n"
        );
        let cases = [
            (Value::Null, "'NoneType' object has no attribute 'get'"),
            (Value::Bool(true), "'bool' object has no attribute 'get'"),
            (
                Value::Int("1".into()),
                "'int' object has no attribute 'get'",
            ),
            (Value::Float(1.5), "'float' object has no attribute 'get'"),
            (
                Value::Str("s".into()),
                "'str' object has no attribute 'get'",
            ),
            (Value::Arr(vec![]), "'list' object has no attribute 'get'"),
            (Value::Obj(vec![]), "'dict' object has no attribute 'get'"),
        ];
        for (val, expected) in cases {
            let err = Crash::attribute(&val, "get");
            assert_eq!(err.class, "AttributeError");
            assert_eq!(err.msg, expected);
        }
    }

    #[test]
    fn os_errors_classify_and_format() {
        let not_found = std::fs::read("/definitely/not/here").unwrap_err();
        let c_named = Crash::os(&not_found, Some("/definitely/not/here"));
        assert_eq!(c_named.class, "FileNotFoundError");
        assert_eq!(
            c_named.msg,
            "[Errno 2] No such file or directory: '/definitely/not/here'"
        );
        let c_plain = Crash::os(&not_found, None);
        assert_eq!(c_plain.class, "FileNotFoundError");
        assert_eq!(c_plain.msg, "[Errno 2] No such file or directory");

        let perm = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied");
        assert_eq!(Crash::os(&perm, None).class, "PermissionError");

        let is_dir = std::io::Error::from_raw_os_error(21);
        assert_eq!(Crash::os(&is_dir, Some("dir")).class, "IsADirectoryError");

        let not_dir = std::io::Error::from_raw_os_error(20);
        assert_eq!(Crash::os(&not_dir, None).class, "NotADirectoryError");

        let generic = std::io::Error::other("custom failure");
        assert_eq!(
            Crash::os(&generic, None),
            Crash::new("OSError", "[Errno 0] custom failure")
        );
    }

    #[test]
    fn value_operations_and_errors_match_cpython() {
        let obj = loads(r#"{"a": 1, "a": 2, "b": "hi"}"#).unwrap();
        let arr = loads(r#"["x", 3]"#).unwrap();
        let text = Value::Str("café".into());
        let flag = Value::Bool(false);

        assert_eq!(
            get_or(&obj, "b", Value::Null).unwrap(),
            Value::Str("hi".into())
        );
        assert_eq!(
            get_or(&obj, "missing", Value::Bool(true)).unwrap(),
            Value::Bool(true)
        );
        assert_eq!(
            get_or(&arr, "a", Value::Null).unwrap_err(),
            Crash::new("AttributeError", "'list' object has no attribute 'get'")
        );

        assert_eq!(as_str(&text, "strip").unwrap(), "café");
        assert_eq!(
            as_str(&flag, "strip").unwrap_err(),
            Crash::new("AttributeError", "'bool' object has no attribute 'strip'")
        );

        assert!(contains(&text, "fé").unwrap());
        assert!(contains(&arr, "x").unwrap());
        assert!(!contains(&arr, "3").unwrap());
        assert!(contains(&obj, "a").unwrap());
        assert_eq!(
            contains(&flag, "a").unwrap_err(),
            Crash::new("TypeError", "argument of type 'bool' is not iterable")
        );

        assert_eq!(iterate(&arr).unwrap().len(), 2);
        assert_eq!(
            iterate(&obj).unwrap(),
            vec![Value::Str("a".into()), Value::Str("b".into())]
        );
        assert_eq!(iterate(&text).unwrap().len(), 4);
        assert_eq!(
            iterate(&flag).unwrap_err(),
            Crash::new("TypeError", "'bool' object is not iterable")
        );

        assert_eq!(index(&obj, "b").unwrap(), Value::Str("hi".into()));
        assert_eq!(index(&obj, "k").unwrap_err(), Crash::new("KeyError", "'k'"));
        assert_eq!(
            index(&obj, "it's").unwrap_err(),
            Crash::new("KeyError", "\"it's\"")
        );
        assert_eq!(
            index(&arr, "a").unwrap_err(),
            Crash::new(
                "TypeError",
                "list indices must be integers or slices, not str"
            )
        );
        assert_eq!(
            index(&text, "a").unwrap_err(),
            Crash::new("TypeError", "string indices must be integers, not 'str'")
        );
        assert_eq!(
            index(&flag, "a").unwrap_err(),
            Crash::new("TypeError", "'bool' object is not subscriptable")
        );

        assert_eq!(len(&arr).unwrap(), 2);
        assert_eq!(len(&obj).unwrap(), 2);
        assert_eq!(len(&text).unwrap(), 4);
        assert_eq!(
            len(&flag).unwrap_err(),
            Crash::new("TypeError", "object of type 'bool' has no len()")
        );

        assert_eq!(
            Crash::new("StopIteration", "").traceback(),
            "Traceback (most recent call last):\n  File \"<rust port>\", line 0, in <module>\nStopIteration\n"
        );
        assert!(Crash::new("json.decoder.JSONDecodeError", "bad").is_value_error());
        assert!(!Crash::new("TypeError", "bad").is_value_error());
        assert_eq!(Crash::system_exit("bye"), Crash::new("SystemExit", "bye"));
        assert_eq!(
            Crash::from_text("KeyError: 'x'"),
            Crash::new("KeyError", "'x'")
        );
        assert_eq!(
            Crash::from_text("some plain message"),
            Crash::new("Exception", "some plain message")
        );
        assert_eq!(get_ref(&obj, "b").unwrap(), Some(&Value::Str("hi".into())));
        assert_eq!(index_ref(&obj, "b").unwrap(), &Value::Str("hi".into()));
        assert_eq!(items(&obj).unwrap().len(), 2);
        assert!(items(&arr).is_err());
        assert!(hashable(&text).is_ok());
        assert_eq!(
            hashable(&arr).unwrap_err(),
            Crash::new("TypeError", "unhashable type: 'list'")
        );
    }
}
