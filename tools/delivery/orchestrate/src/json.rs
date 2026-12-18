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

//! Std-only Go-compatible JSON marshaling and `unitMeta` / string-map
//! decoding for `//tools/delivery/orchestrate`, reusing
//! `vitruvian_pycompat::json` for parsing and `vitruvian_gocompat` for
//! UTF-8 lossy conversion and Unicode SimpleFold matching.

use vitruvian_gocompat::{gostd, unicode};
use vitruvian_pycompat::json::{loads, Value};

pub use vitruvian_gocompat::gostd::go_lossy as go_string;

fn write_json_string(out: &mut Vec<u8>, s: &str) {
    out.push(b'"');
    let mut start = 0;
    for (i, c) in s.char_indices() {
        let esc: Option<&[u8]> = match c {
            '"' => Some(b"\\\""),
            '\\' => Some(b"\\\\"),
            '\x08' => Some(b"\\b"),
            '\x0c' => Some(b"\\f"),
            '\n' => Some(b"\\n"),
            '\r' => Some(b"\\r"),
            '\t' => Some(b"\\t"),
            '<' => Some(b"\\u003c"),
            '>' => Some(b"\\u003e"),
            '&' => Some(b"\\u0026"),
            '\u{2028}' => Some(b"\\u2028"),
            '\u{2029}' => Some(b"\\u2029"),
            c if (c as u32) < 0x20 => {
                out.extend_from_slice(&s.as_bytes()[start..i]);
                let b = c as u8;
                const HEX: &[u8; 16] = b"0123456789abcdef";
                out.extend_from_slice(&[
                    b'\\',
                    b'u',
                    b'0',
                    b'0',
                    HEX[(b >> 4) as usize],
                    HEX[(b & 0xf) as usize],
                ]);
                start = i + c.len_utf8();
                continue;
            }
            _ => None,
        };
        if let Some(seq) = esc {
            out.extend_from_slice(&s.as_bytes()[start..i]);
            out.extend_from_slice(seq);
            start = i + c.len_utf8();
        }
    }
    out.extend_from_slice(&s.as_bytes()[start..]);
    out.push(b'"');
}

fn push_indent(out: &mut Vec<u8>, pretty: bool, depth: usize) {
    if !pretty {
        return;
    }
    out.push(b'\n');
    for _ in 0..depth {
        out.extend_from_slice(b"  ");
    }
}

fn write_key(out: &mut Vec<u8>, key: &str, pretty: bool, depth: usize, first: bool) {
    if !first {
        out.push(b',');
    }
    push_indent(out, pretty, depth);
    write_json_string(out, key);
    if pretty {
        out.extend_from_slice(b": ");
    } else {
        out.push(b':');
    }
}

fn write_string_slice(out: &mut Vec<u8>, v: &Option<Vec<String>>, pretty: bool, depth: usize) {
    let Some(items) = v else {
        out.extend_from_slice(b"null");
        return;
    };
    if items.is_empty() {
        out.extend_from_slice(b"[]");
        return;
    }
    out.push(b'[');
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(b',');
        }
        push_indent(out, pretty, depth + 1);
        write_json_string(out, item);
    }
    push_indent(out, pretty, depth);
    out.push(b']');
}

fn write_manifest_unit(out: &mut Vec<u8>, u: &crate::ManifestUnit, pretty: bool, depth: usize) {
    out.push(b'{');
    write_key(out, "name", pretty, depth + 1, true);
    write_json_string(out, &u.name);
    write_key(out, "affected", pretty, depth + 1, false);
    out.extend_from_slice(if u.affected { b"true" } else { b"false" });
    write_key(out, "computed_by", pretty, depth + 1, false);
    write_json_string(out, &u.computed_by);
    write_key(out, "reason", pretty, depth + 1, false);
    write_json_string(out, &u.reason);
    write_key(out, "environments", pretty, depth + 1, false);
    write_string_slice(out, &u.environments, pretty, depth + 1);
    write_key(out, "kind", pretty, depth + 1, false);
    write_json_string(out, &u.kind);
    write_key(out, "github_environment", pretty, depth + 1, false);
    write_json_string(out, &u.github_environment);
    write_key(out, "run", pretty, depth + 1, false);
    write_json_string(out, &u.run);
    write_key(out, "base", pretty, depth + 1, false);
    write_json_string(out, &u.base);
    push_indent(out, pretty, depth);
    out.push(b'}');
}

fn write_manifest(out: &mut Vec<u8>, m: &crate::Manifest, pretty: bool) {
    out.push(b'{');
    write_key(out, "schema", pretty, 1, true);
    out.extend_from_slice(m.schema.to_string().as_bytes());
    write_key(out, "commit", pretty, 1, false);
    write_json_string(out, &m.commit);
    write_key(out, "before", pretty, 1, false);
    write_json_string(out, &m.before);
    write_key(out, "computed_by", pretty, 1, false);
    write_json_string(out, &m.computed_by);
    if !m.reason.is_empty() {
        write_key(out, "reason", pretty, 1, false);
        write_json_string(out, &m.reason);
    }
    write_key(out, "units", pretty, 1, false);
    if m.units.is_empty() {
        out.extend_from_slice(b"[]");
    } else {
        out.push(b'[');
        for (i, u) in m.units.iter().enumerate() {
            if i > 0 {
                out.push(b',');
            }
            push_indent(out, pretty, 2);
            write_manifest_unit(out, u, pretty, 2);
        }
        push_indent(out, pretty, 1);
        out.push(b']');
    }
    push_indent(out, pretty, 0);
    out.push(b'}');
}

/// `json.Marshal(m)`.
pub fn marshal(m: &crate::Manifest) -> Vec<u8> {
    let mut out = Vec::new();
    write_manifest(&mut out, m, false);
    out
}

/// `json.MarshalIndent(m, "", "  ")`.
pub fn marshal_indent(m: &crate::Manifest) -> Vec<u8> {
    let mut out = Vec::new();
    write_manifest(&mut out, m, true);
    out
}

/// A parsed JSON value preserving literal number text and document key order.
#[derive(Debug, Clone, PartialEq)]
pub enum GoValue {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<GoValue>),
    Obj(Vec<(String, GoValue)>),
}

impl GoValue {
    fn kind(&self) -> &'static str {
        match self {
            GoValue::Null => "null",
            GoValue::Bool(_) => "bool",
            GoValue::Num(_) => "number",
            GoValue::Str(_) => "string",
            GoValue::Arr(_) => "array",
            GoValue::Obj(_) => "object",
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            GoValue::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&Vec<GoValue>> {
        match self {
            GoValue::Arr(items) => Some(items),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&GoValue> {
        match self {
            GoValue::Obj(pairs) => pairs.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

#[cfg(test)]
pub fn marshal_value(v: &GoValue) -> Vec<u8> {
    let mut out = Vec::new();
    write_go_value(&mut out, v, false, 0);
    out
}

#[cfg(test)]
pub fn marshal_value_indent(v: &GoValue) -> Vec<u8> {
    let mut out = Vec::new();
    write_go_value(&mut out, v, true, 0);
    out
}

#[cfg(test)]
fn write_go_value(out: &mut Vec<u8>, v: &GoValue, pretty: bool, depth: usize) {
    match v {
        GoValue::Null => out.extend_from_slice(b"null"),
        GoValue::Bool(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
        GoValue::Num(n) => out.extend_from_slice(n.as_bytes()),
        GoValue::Str(s) => write_json_string(out, s),
        GoValue::Arr(items) => {
            if items.is_empty() {
                out.extend_from_slice(b"[]");
                return;
            }
            out.push(b'[');
            for (i, it) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                push_indent(out, pretty, depth + 1);
                write_go_value(out, it, pretty, depth + 1);
            }
            push_indent(out, pretty, depth);
            out.push(b']');
        }
        GoValue::Obj(pairs) => {
            if pairs.is_empty() {
                out.extend_from_slice(b"{}");
                return;
            }
            out.push(b'{');
            for (i, (k, val)) in pairs.iter().enumerate() {
                write_key(out, k, pretty, depth + 1, i == 0);
                write_go_value(out, val, pretty, depth + 1);
            }
            push_indent(out, pretty, depth);
            out.push(b'}');
        }
    }
}

#[cfg(test)]
impl std::ops::Index<&str> for GoValue {
    type Output = GoValue;
    fn index(&self, key: &str) -> &GoValue {
        static NULL: GoValue = GoValue::Null;
        self.get(key).unwrap_or(&NULL)
    }
}

#[cfg(test)]
impl PartialEq<bool> for GoValue {
    fn eq(&self, other: &bool) -> bool {
        matches!(self, GoValue::Bool(b) if b == other)
    }
}

#[cfg(test)]
impl PartialEq<str> for GoValue {
    fn eq(&self, other: &str) -> bool {
        matches!(self, GoValue::Str(s) if s == other)
    }
}

#[cfg(test)]
impl PartialEq<&str> for GoValue {
    fn eq(&self, other: &&str) -> bool {
        matches!(self, GoValue::Str(s) if s == *other)
    }
}

#[cfg(test)]
impl PartialEq<i64> for GoValue {
    fn eq(&self, other: &i64) -> bool {
        matches!(self, GoValue::Num(n) if n.parse::<i64>().ok() == Some(*other))
    }
}

fn from_pycompat(v: &Value) -> Result<GoValue, String> {
    match v {
        Value::Null => Ok(GoValue::Null),
        Value::Bool(b) => Ok(GoValue::Bool(*b)),
        Value::Int(s) => Ok(GoValue::Num(s.clone())),
        Value::Float(f) => {
            if !f.is_finite() {
                return Err(format!("non-finite float in JSON: {f}"));
            }
            Ok(GoValue::Num(f.to_string()))
        }
        Value::Str(s) => Ok(GoValue::Str(s.clone())),
        Value::Arr(items) => items
            .iter()
            .map(from_pycompat)
            .collect::<Result<Vec<_>, _>>()
            .map(GoValue::Arr),
        Value::Obj(pairs) => pairs
            .iter()
            .map(|(k, val)| Ok((k.clone(), from_pycompat(val)?)))
            .collect::<Result<Vec<_>, String>>()
            .map(GoValue::Obj),
    }
}

/// Parses strict JSON bytes into [`GoValue`] via `vitruvian_pycompat::json::loads`.
pub fn parse(data: &[u8]) -> Result<GoValue, String> {
    let text = gostd::go_lossy(data);
    let parsed = loads(&text).map_err(|e| e.to_string())?;
    from_pycompat(&parsed)
}

fn fold_rune(c: char) -> char {
    match c {
        '\u{0131}' => '\u{0131}',
        '\u{212A}' => 'K',
        '\u{212B}' => '\u{00C5}',
        '\u{2126}' => '\u{03A9}',
        '\u{03F4}' => '\u{0398}',
        '\u{1E9E}' => '\u{00DF}',
        _ => unicode::to_upper(c),
    }
}

fn fold_eq(a: &str, b: &str) -> bool {
    a.chars().map(fold_rune).eq(b.chars().map(fold_rune))
}

fn decode_string(val: &GoValue, field: &str) -> Result<String, String> {
    match val {
        GoValue::Str(s) => Ok(s.clone()),
        GoValue::Null => Ok(String::new()),
        other => Err(format!(
            "json: cannot unmarshal {} into Go struct field unitMeta.{field} of type string",
            other.kind()
        )),
    }
}

fn decode_i64(val: &GoValue, field: &str) -> Result<i64, String> {
    match val {
        GoValue::Num(t) => t.parse::<i64>().map_err(|_| {
            format!("json: cannot unmarshal number {t} into Go struct field unitMeta.{field} of type int")
        }),
        GoValue::Null => Ok(0),
        other => Err(format!(
            "json: cannot unmarshal {} into Go struct field unitMeta.{field} of type int",
            other.kind()
        )),
    }
}

fn decode_strings(val: &GoValue, field: &str) -> Result<Option<Vec<String>>, String> {
    match val {
        GoValue::Null => Ok(None),
        GoValue::Arr(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(decode_string(item, field)?);
            }
            Ok(Some(out))
        }
        other => Err(format!(
            "json: cannot unmarshal {} into Go struct field unitMeta.{field} of type []string",
            other.kind()
        )),
    }
}

/// Decodes a JSON object into key/value pairs matching `json.Unmarshal(raw, &map[string]string)`.
pub fn decode_string_map(raw: &[u8]) -> Option<Vec<(String, String)>> {
    match parse(raw).ok()? {
        GoValue::Null => Some(Vec::new()),
        GoValue::Obj(entries) => {
            let mut out = Vec::with_capacity(entries.len());
            for (k, v) in entries {
                match v {
                    GoValue::Str(s) => out.push((k, s)),
                    GoValue::Null => out.push((k, String::new())),
                    _ => return None,
                }
            }
            Some(out)
        }
        _ => None,
    }
}

/// `tools/delivery/defs.bzl`'s metadata, as `unitMeta` decodes it.
#[derive(Debug, Clone, Default)]
pub struct UnitMeta {
    pub schema: i64,
    pub name: String,
    pub kind: String,
    pub run: String,
    pub build: String,
    pub environments: Option<Vec<String>>,
    pub github_environment: String,
    pub promotion: String,
    pub companions: Option<Vec<String>>,
    pub extra_paths: Option<Vec<String>>,
    pub exclude_paths: Option<Vec<String>>,
    pub graph_targets: Option<Vec<String>>,
    pub preflight: String,
    pub package: String,
}

const FIELDS: &[&str] = &[
    "schema",
    "name",
    "kind",
    "run",
    "build",
    "environments",
    "github_environment",
    "promotion",
    "companions",
    "extra_paths",
    "exclude_paths",
    "graph_targets",
    "preflight",
    "package",
];

/// `json.Unmarshal(raw, &unitMeta{})`.
pub fn decode_unit_meta(raw: &[u8]) -> Result<UnitMeta, String> {
    let v = parse(raw)?;
    let mut meta = UnitMeta::default();
    let pairs = match &v {
        GoValue::Null => return Ok(meta),
        GoValue::Obj(p) => p,
        other => {
            return Err(format!(
                "json: cannot unmarshal {} into Go value of type main.unitMeta",
                other.kind()
            ));
        }
    };
    for &field in FIELDS {
        let matched = pairs
            .iter()
            .find(|(k, _)| k == field)
            .or_else(|| pairs.iter().rev().find(|(k, _)| fold_eq(k, field)));
        let Some((_, val)) = matched else { continue };
        match field {
            "schema" => meta.schema = decode_i64(val, field)?,
            "name" => meta.name = decode_string(val, field)?,
            "kind" => meta.kind = decode_string(val, field)?,
            "run" => meta.run = decode_string(val, field)?,
            "build" => meta.build = decode_string(val, field)?,
            "environments" => meta.environments = decode_strings(val, field)?,
            "github_environment" => meta.github_environment = decode_string(val, field)?,
            "promotion" => meta.promotion = decode_string(val, field)?,
            "companions" => meta.companions = decode_strings(val, field)?,
            "extra_paths" => meta.extra_paths = decode_strings(val, field)?,
            "exclude_paths" => meta.exclude_paths = decode_strings(val, field)?,
            "graph_targets" => meta.graph_targets = decode_strings(val, field)?,
            "preflight" => meta.preflight = decode_string(val, field)?,
            _ => meta.package = decode_string(val, field)?,
        }
    }
    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Manifest, ManifestUnit};

    #[test]
    fn unit_meta_decoding_and_errors() {
        let m = decode_unit_meta(
            br#"{"NAME":"a","name":"b","EXTRA_PATHS":["p/"]}"#,
        )
        .unwrap();
        assert_eq!(m.name, "b");
        assert_eq!(m.extra_paths, Some(vec!["p/".to_string()]));
        assert_eq!(decode_unit_meta(b"null").unwrap().name, "");
        assert_eq!(
            decode_unit_meta(br#"{"extra_paths":[]}"#)
                .unwrap()
                .extra_paths,
            Some(vec![])
        );
        assert_eq!(
            decode_unit_meta(br#"{"extra_paths":null}"#)
                .unwrap()
                .extra_paths,
            None
        );
        assert_eq!(
            decode_unit_meta(br#"{"schema":"1"}"#).unwrap_err(),
            "json: cannot unmarshal string into Go struct field unitMeta.schema of type int"
        );
        assert_eq!(
            decode_unit_meta(br#"{"schema":1.5}"#).unwrap_err(),
            "json: cannot unmarshal number 1.5 into Go struct field unitMeta.schema of type int"
        );
        assert_eq!(
            decode_unit_meta(b"[]").unwrap_err(),
            "json: cannot unmarshal array into Go value of type main.unitMeta"
        );
        assert!(decode_unit_meta(br#"{"schema":NaN}"#).is_err());
    }

    #[test]
    fn marshal_escapes_like_go() {
        let v = GoValue::Arr(vec![GoValue::Str("<a&b>\u{2028}\n\u{1}".to_string())]);
        assert_eq!(
            String::from_utf8(marshal_value(&v)).unwrap(),
            r#"["\u003ca\u0026b\u003e\u2028\n\u0001"]"#
        );
    }

    #[test]
    fn manifest_marshal_exact_bytes_and_escaping() {
        let m = Manifest {
            schema: 1,
            commit: "abc123".into(),
            before: "def456".into(),
            computed_by: "paths".into(),
            reason: String::new(),
            units: vec![
                ManifestUnit {
                    name: "unit-a".into(),
                    affected: true,
                    computed_by: "paths".into(),
                    reason:
                        "<tag>&\"quote\"\\slash\u{2028}\u{2029}\x00\x01\x08\x0c\n\r\té\u{1f600}"
                            .into(),
                    environments: Some(vec!["development".into(), "production".into()]),
                    kind: "cloud-run".into(),
                    github_environment: "app-{env}".into(),
                    run: "//a:deploy".into(),
                    base: "def456".into(),
                },
                ManifestUnit {
                    name: "unit-b".into(),
                    affected: false,
                    computed_by: "fail-open".into(),
                    reason: "ok".into(),
                    environments: None,
                    kind: "pulumi".into(),
                    github_environment: "b-{env}".into(),
                    run: "//b:up".into(),
                    base: "def456".into(),
                },
                ManifestUnit {
                    name: "unit-c".into(),
                    affected: false,
                    computed_by: "paths".into(),
                    reason: String::new(),
                    environments: Some(vec![]),
                    kind: "publish".into(),
                    github_environment: String::new(),
                    run: "//c:pub".into(),
                    base: "def456".into(),
                },
            ],
        };

        let want_compact = concat!(
            r#"{"schema":1,"commit":"abc123","before":"def456","computed_by":"paths","units":["#,
            r#"{"name":"unit-a","affected":true,"computed_by":"paths","reason":"\u003ctag\u003e\u0026\"quote\"\\slash\u2028\u2029\u0000\u0001\b\f\n\r\té😀","environments":["development","production"],"kind":"cloud-run","github_environment":"app-{env}","run":"//a:deploy","base":"def456"},"#,
            r#"{"name":"unit-b","affected":false,"computed_by":"fail-open","reason":"ok","environments":null,"kind":"pulumi","github_environment":"b-{env}","run":"//b:up","base":"def456"},"#,
            r#"{"name":"unit-c","affected":false,"computed_by":"paths","reason":"","environments":[],"kind":"publish","github_environment":"","run":"//c:pub","base":"def456"}"#,
            r#"]}"#,
        );
        assert_eq!(String::from_utf8(marshal(&m)).unwrap(), want_compact);

        let want_pretty = concat!(
            "{\n",
            "  \"schema\": 1,\n",
            "  \"commit\": \"abc123\",\n",
            "  \"before\": \"def456\",\n",
            "  \"computed_by\": \"paths\",\n",
            "  \"units\": [\n",
            "    {\n",
            "      \"name\": \"unit-a\",\n",
            "      \"affected\": true,\n",
            "      \"computed_by\": \"paths\",\n",
            "      \"reason\": \"\\u003ctag\\u003e\\u0026\\\"quote\\\"\\\\slash\\u2028\\u2029\\u0000\\u0001\\b\\f\\n\\r\\té😀\",\n",
            "      \"environments\": [\n",
            "        \"development\",\n",
            "        \"production\"\n",
            "      ],\n",
            "      \"kind\": \"cloud-run\",\n",
            "      \"github_environment\": \"app-{env}\",\n",
            "      \"run\": \"//a:deploy\",\n",
            "      \"base\": \"def456\"\n",
            "    },\n",
            "    {\n",
            "      \"name\": \"unit-b\",\n",
            "      \"affected\": false,\n",
            "      \"computed_by\": \"fail-open\",\n",
            "      \"reason\": \"ok\",\n",
            "      \"environments\": null,\n",
            "      \"kind\": \"pulumi\",\n",
            "      \"github_environment\": \"b-{env}\",\n",
            "      \"run\": \"//b:up\",\n",
            "      \"base\": \"def456\"\n",
            "    },\n",
            "    {\n",
            "      \"name\": \"unit-c\",\n",
            "      \"affected\": false,\n",
            "      \"computed_by\": \"paths\",\n",
            "      \"reason\": \"\",\n",
            "      \"environments\": [],\n",
            "      \"kind\": \"publish\",\n",
            "      \"github_environment\": \"\",\n",
            "      \"run\": \"//c:pub\",\n",
            "      \"base\": \"def456\"\n",
            "    }\n",
            "  ]\n",
            "}",
        );
        assert_eq!(String::from_utf8(marshal_indent(&m)).unwrap(), want_pretty);
    }

    #[test]
    fn string_map() {
        assert_eq!(decode_string_map(b"{not json"), None);
        assert_eq!(decode_string_map(br#"{"a":1}"#), None);
        assert_eq!(
            decode_string_map(br#"{"a":"x"}"#),
            Some(vec![("a".into(), "x".into())])
        );
    }
}
