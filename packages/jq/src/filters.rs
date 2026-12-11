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

//! The small jq programs the shell-script ports keep running over API
//! answers (`.KEY`, `.KEY // empty`, `.LIST[]? | select(.F == $x) | .OUT`,
//! `-S 'del(.KEY)'`), built once from the [`crate::run`] combinators.

use crate::format::compact_sorted;
use crate::parse::{parse_stream, StreamItem};
use crate::run::{each, one, or_empty, run, Produced, RunOptions, RunResult};
use crate::value::Value;

/// `.KEY`.
pub fn field(key: &str) -> impl Fn(&Value) -> Produced + '_ {
    move |v: &Value| one(v.index(key))
}

/// `.KEY // empty`: the field when truthy; an error on the left still counts.
pub fn field_or_empty(key: &str) -> impl Fn(&Value) -> Produced + '_ {
    move |v: &Value| or_empty(one(v.index(key)))
}

/// `.KEY[]?`: the elements of an array or object field, none for anything
/// else; indexing a non-object (other than null) is still an error.
pub fn iter_opt(v: &Value, key: &str) -> Result<Vec<Value>, String> {
    v.index(key).map(|a| a.iterate_opt())
}

/// `select(.FIELD == $want) | .OUT`.
pub fn select_eq_then<'a>(
    field: &'a str,
    want: &'a str,
    out: &'a str,
) -> impl Fn(&Value) -> Produced + 'a {
    move |e: &Value| match e.index(field) {
        Ok(f) if f.is_str(want) => one(e.index(out)),
        Ok(_) => (Vec::new(), None),
        Err(err) => (Vec::new(), Some(err)),
    }
}

/// `.LIST[]? | select(.FIELD == $want) | .OUT`: every match, in order.
pub fn select_each(v: &Value, list: &str, field: &str, want: &str, out: &str) -> Produced {
    each(iter_opt(v, list), select_eq_then(field, want, out))
}

/// `jq -r FILTER`.
pub fn run_raw(input: &[u8], filter: impl FnMut(&Value) -> Produced) -> RunResult {
    run(input, RunOptions::raw(), filter)
}

/// `jq -S -c 'del(.KEY)'` over a stream, one line per value; `None` where jq
/// would fail (a parse error, or a value that is neither an object nor null).
pub fn sorted_compact_without(input: &[u8], key: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for item in parse_stream(input) {
        match item {
            StreamItem::Value(mut v, _) => {
                v.del_key(key).ok()?;
                out.push(compact_sorted(&v));
            }
            StreamItem::ParseError(_) => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(input: &[u8], f: impl FnMut(&Value) -> Produced) -> (String, i32) {
        let r = run_raw(input, f);
        (r.stdout_string(), r.status)
    }

    #[test]
    fn fields() {
        assert_eq!(raw(br#"{"s":"x"}"#, field("s")), ("x\n".into(), 0));
        assert_eq!(raw(b"{}", field("s")), ("null\n".into(), 0));
        assert_eq!(raw(br#""s""#, field("s")), ("".into(), 5));
        assert_eq!(raw(br#"{"s":null}"#, field_or_empty("s")), ("".into(), 0));
        assert_eq!(raw(br#"{"s":"y"}"#, field_or_empty("s")), ("y\n".into(), 0));
        assert_eq!(raw(br#""s""#, field_or_empty("s")).1, 5);
    }

    #[test]
    fn selections() {
        let item = br#"{"a":[{"f":"x","id":"1"},{"f":"y","id":"2"},{"f":"x","id":"3"}]}"#;
        let sel = |v: &Value| select_each(v, "a", "f", "x", "id");
        assert_eq!(raw(item, sel), ("1\n3\n".into(), 0));
        assert_eq!(raw(br#"{"a":5}"#, sel), ("".into(), 0));
        assert_eq!(raw(br#"{"a":["x"]}"#, sel), ("".into(), 5));
        assert_eq!(raw(br#""s""#, sel), ("".into(), 5));
        assert_eq!(iter_opt(&Value::Null, "a"), Ok(vec![]));
    }

    #[test]
    fn delete_and_sort() {
        assert_eq!(
            sorted_compact_without(
                br#"{"b":1,"version":"2","a":{"d":1,"c":2}} null"#,
                "version"
            ),
            Some(vec![
                "{\"a\":{\"c\":2,\"d\":1},\"b\":1}".to_string(),
                "null".to_string()
            ])
        );
        assert_eq!(sorted_compact_without(b"[]", "version"), None);
        assert_eq!(sorted_compact_without(b"{", "version"), None);
        assert_eq!(sorted_compact_without(b"", "version"), Some(vec![]));
    }
}
