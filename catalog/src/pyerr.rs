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

//! Thin adapter over `vitruvian_pycompat::pyerr` preserving `catalog`'s `Res`,
//! `Stop`, file I/O helpers, and `decode_utf8_py`/`decode_ascii`.

use std::io::Write;

use crate::json::Value;
pub use vitruvian_pycompat::pyerr::Crash;

pub type Res<T> = Result<T, Crash>;

/// The modules ported from the scripts call an exception a Stop.
pub type Stop = Crash;

/// `str(OSError)` for an error about a file: `[Errno N] text: 'name'`.
pub fn os_error_with_name(err: &std::io::Error, filename: &str) -> String {
    vitruvian_pycompat::pyerr::os_error_message(err, Some(filename))
}

/// `str(OSError)` with no file name: `[Errno N] text`.
pub fn os_error_plain(err: &std::io::Error) -> String {
    vitruvian_pycompat::pyerr::os_error_message(err, None)
}

pub fn os_stop<P: AsRef<std::path::Path>>(err: &std::io::Error, filename: P) -> Crash {
    Crash::os(err, Some(&filename.as_ref().to_string_lossy()))
}

pub fn os_error<P: AsRef<std::path::Path>>(err: &std::io::Error, filename: P) -> Crash {
    Crash::os(err, Some(&filename.as_ref().to_string_lossy()))
}

pub fn key_error(key: &str) -> Crash {
    Crash::key_error(key)
}

pub fn no_attribute(v: &Value, attr: &str) -> Crash {
    Crash::attribute(v, attr)
}

/// How the program ends on an uncaught exception: SystemExit prints its
/// message and exits 1; anything else prints a traceback and exits 1.
pub fn finish(c: &Crash) -> i32 {
    let _ = std::io::stdout().flush();
    if c.class == "SystemExit" {
        eprintln!("{}", c.msg);
    } else {
        eprint!("{}", c.traceback());
    }
    1
}

/// CPython's UTF-8 decoder: the text, or the UnicodeDecodeError it raises,
/// with the same byte range and reason. `surrogatepass` lets an encoded
/// surrogate through (as U+FFFD, which a Rust string can hold).
pub fn decode_utf8_py(bytes: &[u8], surrogatepass: bool) -> Res<String> {
    vitruvian_pycompat::pystr::decode_utf8_py(bytes, surrogatepass)
        .map_err(|e| Crash::new("UnicodeDecodeError", e.message()))
}

/// `bytes.decode("ascii")`.
pub fn decode_ascii(bytes: &[u8]) -> Res<String> {
    match bytes.iter().position(|b| *b >= 0x80) {
        None => Ok(bytes.iter().map(|b| *b as char).collect()),
        Some(at) => Err(Crash::new(
            "UnicodeDecodeError",
            format!(
                "'ascii' codec can't decode byte 0x{:02x} in position {}: ordinal not in range(128)",
                bytes[at], at
            ),
        )),
    }
}

/// `path.read_text(encoding="utf-8")`: the file's text, newlines as they
/// are written on a POSIX system (universal newlines turn \r\n and \r into
/// \n).
pub fn read_text(path: &str) -> Res<String> {
    let data = std::fs::read(path).map_err(|e| Crash::os(&e, Some(path)))?;
    Ok(universal_newlines(&decode_utf8_py(&data, false)?))
}

/// `path.read_text(encoding="ascii")`.
pub fn read_text_ascii(path: &str) -> Res<String> {
    let data = std::fs::read(path).map_err(|e| Crash::os(&e, Some(path)))?;
    Ok(universal_newlines(&decode_ascii(&data)?))
}

pub fn read_bytes(path: &str) -> Res<Vec<u8>> {
    std::fs::read(path).map_err(|e| Crash::os(&e, Some(path)))
}

pub fn write_bytes(path: &str, data: &[u8]) -> Res<()> {
    std::fs::write(path, data).map_err(|e| Crash::os(&e, Some(path)))
}

/// Text mode's reading of line ends.
pub fn universal_newlines(s: &str) -> String {
    if !s.contains('\r') {
        return s.to_string();
    }
    s.replace("\r\n", "\n").replace('\r', "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_errors_match_cpython() {
        assert_eq!(decode_utf8_py(b"ok\xc3\xa9", false).unwrap(), "ok\u{e9}");
        let e = decode_utf8_py(b"a\xffb", false).unwrap_err();
        assert_eq!(
            e.msg,
            "'utf-8' codec can't decode byte 0xff in position 1: invalid start byte"
        );
        let e = decode_utf8_py(b"\xe2\x82", false).unwrap_err();
        assert_eq!(
            e.msg,
            "'utf-8' codec can't decode bytes in position 0-1: unexpected end of data"
        );
        let e = decode_utf8_py(b"\xf0\x90\x28", false).unwrap_err();
        assert_eq!(
            e.msg,
            "'utf-8' codec can't decode bytes in position 0-1: invalid continuation byte"
        );
        let e = decode_utf8_py(b"\xe0\x80\x80", false).unwrap_err();
        assert_eq!(
            e.msg,
            "'utf-8' codec can't decode byte 0xe0 in position 0: invalid continuation byte"
        );
        assert!(decode_utf8_py(b"\xed\xa0\x80", false).is_err());
        assert_eq!(decode_utf8_py(b"\xed\xa0\x80", true).unwrap(), "\u{FFFD}");
    }

    #[test]
    fn os_errors_name_the_file() {
        let e = std::fs::read("/definitely/not/here").unwrap_err();
        let c = Crash::os(&e, Some("/definitely/not/here"));
        assert_eq!(c.class, "FileNotFoundError");
        assert_eq!(
            c.msg,
            "[Errno 2] No such file or directory: '/definitely/not/here'"
        );
    }
}
