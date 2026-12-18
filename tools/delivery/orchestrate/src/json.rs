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
#[cfg(test)]
pub use vitruvian_pycompat::json::{dumps, Value as JsonValue};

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

/// Ensures parsed JSON contains no non-finite floats (`NaN` / `Infinity`),
/// matching Go's `encoding/json` rejection of non-standard float tokens.
fn ensure_finite(root: &Value) -> Result<(), String> {
    let mut stack = vec![root];
    while let Some(v) = stack.pop() {
        match v {
            Value::Float(f) if !f.is_finite() => {
                return Err(format!("non-finite float in JSON: {f}"));
            }
            Value::Arr(items) => stack.extend(items.iter()),
            Value::Obj(pairs) => stack.extend(pairs.iter().map(|(_, val)| val)),
            _ => {}
        }
    }
    Ok(())
}

/// Parses strict JSON bytes into [`JsonValue`] via `vitruvian_pycompat::json::loads`.
pub fn parse(data: &[u8]) -> Result<Value, String> {
    let text = gostd::go_lossy(data);
    let parsed = loads(&text).map_err(|e| e.to_string())?;
    ensure_finite(&parsed)?;
    Ok(parsed)
}

fn kind_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Int(_) | Value::Float(_) => "number",
        Value::Str(_) => "string",
        Value::Arr(_) => "array",
        Value::Obj(_) => "object",
    }
}

fn fold_eq(a: &str, b: &str) -> bool {
    let fold = |c: char| match c {
        '\u{0131}' => '\u{0131}',
        '\u{212A}' => 'K',
        '\u{212B}' => '\u{00C5}',
        '\u{2126}' => '\u{03A9}',
        '\u{03F4}' => '\u{0398}',
        '\u{1E9E}' => '\u{00DF}',
        _ => unicode::to_upper(c),
    };
    a.chars().map(fold).eq(b.chars().map(fold))
}

fn decode_str_field(val: &Value, field: &str) -> Result<String, String> {
    match val {
        Value::Str(s) => Ok(s.clone()),
        Value::Null => Ok(String::new()),
        other => Err(format!(
            "json: cannot unmarshal {} into Go struct field unitMeta.{field} of type string",
            kind_name(other)
        )),
    }
}

fn decode_int_field(val: &Value, field: &str) -> Result<i64, String> {
    match val {
        Value::Int(t) => t.parse::<i64>().map_err(|_| {
            format!("json: cannot unmarshal number {t} into Go struct field unitMeta.{field} of type int")
        }),
        Value::Float(f) => Err(format!(
            "json: cannot unmarshal number {f} into Go struct field unitMeta.{field} of type int"
        )),
        Value::Null => Ok(0),
        other => Err(format!(
            "json: cannot unmarshal {} into Go struct field unitMeta.{field} of type int",
            kind_name(other)
        )),
    }
}

fn decode_str_slice_field(val: &Value, field: &str) -> Result<Option<Vec<String>>, String> {
    match val {
        Value::Null => Ok(None),
        Value::Arr(items) => items
            .iter()
            .map(|item| decode_str_field(item, field))
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        other => Err(format!(
            "json: cannot unmarshal {} into Go struct field unitMeta.{field} of type []string",
            kind_name(other)
        )),
    }
}

/// Decodes a JSON object into key/value pairs matching `json.Unmarshal(raw, &map[string]string)`.
pub fn decode_string_map(raw: &[u8]) -> Option<Vec<(String, String)>> {
    let parsed = parse(raw).ok()?;
    match &parsed {
        Value::Null => Some(Vec::new()),
        Value::Obj(entries) => entries
            .iter()
            .map(|(k, v)| match v {
                Value::Str(s) => Some((k.clone(), s.clone())),
                Value::Null => Some((k.clone(), String::new())),
                _ => None,
            })
            .collect(),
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
        Value::Null => return Ok(meta),
        Value::Obj(p) => p,
        other => {
            return Err(format!(
                "json: cannot unmarshal {} into Go value of type main.unitMeta",
                kind_name(other)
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
            "schema" => meta.schema = decode_int_field(val, field)?,
            "name" => meta.name = decode_str_field(val, field)?,
            "kind" => meta.kind = decode_str_field(val, field)?,
            "run" => meta.run = decode_str_field(val, field)?,
            "build" => meta.build = decode_str_field(val, field)?,
            "environments" => meta.environments = decode_str_slice_field(val, field)?,
            "github_environment" => meta.github_environment = decode_str_field(val, field)?,
            "promotion" => meta.promotion = decode_str_field(val, field)?,
            "companions" => meta.companions = decode_str_slice_field(val, field)?,
            "extra_paths" => meta.extra_paths = decode_str_slice_field(val, field)?,
            "exclude_paths" => meta.exclude_paths = decode_str_slice_field(val, field)?,
            "graph_targets" => meta.graph_targets = decode_str_slice_field(val, field)?,
            "preflight" => meta.preflight = decode_str_field(val, field)?,
            _ => meta.package = decode_str_field(val, field)?,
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
