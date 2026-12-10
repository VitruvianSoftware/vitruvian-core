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
        traceback_with_frame(RUST_PORT_FRAME, &last_line(&self.class, &self.msg))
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

/// The frame line a port prints where Python would name its own file and
/// line, which the port does not have.
pub const RUST_PORT_FRAME: &str = "  File \"<rust port>\", line 0, in <module>";

/// A traceback's last line: `Class: message`, or `Class` alone when the
/// message is empty (as `raise StopIteration` prints).
pub fn last_line(class: &str, msg: &str) -> String {
    if msg.is_empty() {
        class.to_string()
    } else {
        format!("{}: {}", class, msg)
    }
}

/// What Python's excepthook writes: the header, one `frame` line (without
/// its newline), and `last` (the exception's line).
pub fn traceback_with_frame(frame: &str, last: &str) -> String {
    format!("Traceback (most recent call last):\n{}\n{}\n", frame, last)
}

/// [`traceback_with_frame`] for a last line that is already bytes, such as
/// a message holding lone surrogates written with `backslashreplace`.
pub fn traceback_bytes(frame: &str, last: &[u8]) -> Vec<u8> {
    let mut out = traceback_with_frame(frame, "").into_bytes();
    out.pop();
    out.extend_from_slice(last);
    out.push(b'\n');
    out
}

/// `data.decode("utf-8")` (or `errors="surrogatepass"`, which lets an
/// encoded surrogate through as U+FFFD), failing with the
/// UnicodeDecodeError CPython's decoder raises: the same byte range and
/// reason.
pub fn decode_utf8(data: &[u8], surrogatepass: bool) -> Result<String, Crash> {
    pystr::decode_utf8_py(data, surrogatepass)
        .map_err(|e| Crash::new("UnicodeDecodeError", e.message()))
}

/// `bytes.decode("ascii")`.
pub fn decode_ascii(data: &[u8]) -> Result<String, Crash> {
    match data.iter().position(|b| *b >= 0x80) {
        None => Ok(data.iter().map(|b| *b as char).collect()),
        Some(at) => Err(Crash::new(
            "UnicodeDecodeError",
            format!(
                "'ascii' codec can't decode byte 0x{:02x} in position {}: ordinal not in range(128)",
                data[at], at
            ),
        )),
    }
}

/// The UnicodeEncodeError `.encode("utf-8")` raises for the surrogates at
/// `start..end` of `text` (code points).
pub fn utf8_encode_error(text: &[u32], start: usize, end: usize) -> Crash {
    Crash::new(
        "UnicodeEncodeError",
        pystr::utf8_encode_error_message(text, start, end),
    )
}

/// An exception as a port that tracks more than [`Crash`] carries it:
/// whether it is `SystemExit` (printed alone) and what it was raised from.
#[derive(Clone, Debug, PartialEq)]
pub struct PyErr {
    pub class: String,
    pub message: String,
    /// `SystemExit(message)`: printed alone, exit status 1.
    pub exit: bool,
    /// The exception this one was raised from (`raise ... from cause`).
    pub cause: Option<Box<PyErr>>,
}

pub type PyResult<T> = Result<T, PyErr>;

impl PyErr {
    pub fn new(class: &str, message: impl Into<String>) -> PyErr {
        PyErr {
            class: class.to_string(),
            message: message.into(),
            exit: false,
            cause: None,
        }
    }

    /// `raise SystemExit(message)`.
    pub fn exit(message: impl Into<String>) -> PyErr {
        PyErr {
            class: "SystemExit".into(),
            message: message.into(),
            exit: true,
            cause: None,
        }
    }

    /// The last line of the traceback: see [`last_line`].
    pub fn render(&self) -> String {
        last_line(&self.class, &self.message)
    }
}

impl From<Crash> for PyErr {
    fn from(c: Crash) -> Self {
        PyErr::new(&c.class, c.msg)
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
    fn traceback_pieces_and_decoders() {
        assert_eq!(last_line("ValueError", ""), "ValueError");
        assert_eq!(last_line("ValueError", "x"), "ValueError: x");
        assert_eq!(
            traceback_with_frame("  File \"a.py\", in main", "E: m"),
            "Traceback (most recent call last):\n  File \"a.py\", in main\nE: m\n"
        );
        assert_eq!(
            traceback_bytes("  F", b"E: \\udc80"),
            b"Traceback (most recent call last):\n  F\nE: \\udc80\n".to_vec()
        );
        assert_eq!(decode_utf8(b"ok\xc3\xa9", false).unwrap(), "ok\u{e9}");
        assert_eq!(
            decode_utf8(b"a\xffb", false).unwrap_err(),
            Crash::new(
                "UnicodeDecodeError",
                "'utf-8' codec can't decode byte 0xff in position 1: invalid start byte"
            )
        );
        assert_eq!(decode_utf8(b"\xed\xa0\x80", true).unwrap(), "\u{FFFD}");
        assert_eq!(decode_ascii(b"abc").unwrap(), "abc");
        assert_eq!(
            decode_ascii(b"a\xe9").unwrap_err().msg,
            "'ascii' codec can't decode byte 0xe9 in position 1: ordinal not in range(128)"
        );
        assert_eq!(
            utf8_encode_error(&[0x61, 0xD800, 0xDFFF], 1, 3).msg,
            "'utf-8' codec can't encode characters in position 1-2: surrogates not allowed"
        );
        let e: PyErr = Crash::key_error("k").into();
        assert_eq!(e.render(), "KeyError: 'k'");
        assert!(!e.exit && e.cause.is_none());
        let x = PyErr::exit("bye");
        assert!(x.exit);
        assert_eq!(x.class, "SystemExit");
        assert_eq!(PyErr::new("StopIteration", "").render(), "StopIteration");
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
