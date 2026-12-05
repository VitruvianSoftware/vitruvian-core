// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! `jsonc::remove_member`: the member goes, and every other byte stays.

use crate::jsonc::{remove_member, strip_jsonc};

struct Case {
    name: &'static str,
    doc: &'static str,
    path: &'static [&'static str],
    want: &'static str,
}

#[test]
fn removes_the_member_and_keeps_everything_else() {
    let cases = [
        Case {
            name: "middle member with its comment lines",
            doc: r#"{
  "mcp": {
    "servers": {
      // About relay.
      // Second line.
      "vitruvian-desktop-relay-mcp": {
        "type": "local",
        "command": ["/x/vrelay", "mcp"]
      },
      "other": { "url": "http://a//b" }
    }
  }
}
"#,
            path: &["mcp", "servers", "vitruvian-desktop-relay-mcp"],
            want: r#"{
  "mcp": {
    "servers": {
      "other": { "url": "http://a//b" }
    }
  }
}
"#,
        },
        Case {
            name: "last member drops the comma before it and keeps the previous line's comment",
            doc: r#"{
  "servers": {
    "a": 1, // about a
    // about x
    "x": [1, 2]
  }
}"#,
            path: &["servers", "x"],
            want: r#"{
  "servers": {
    "a": 1 // about a
  }
}"#,
        },
        Case {
            name: "only member",
            doc: "{\n  \"mcp\": {\n    \"x\": true\n  }\n}",
            path: &["mcp", "x"],
            want: "{\n  \"mcp\": {\n  }\n}",
        },
        Case {
            name: "only member keeps the comment on the brace line and elsewhere",
            doc: r#"{
  "mcp": { // my servers
    // about x
    "x": true // x note
    // closing note
  }
}"#,
            path: &["mcp", "x"],
            want: r#"{
  "mcp": { // my servers
    // closing note
  }
}"#,
        },
        Case {
            name: "only member on one line",
            doc: r#"{"x": 1}"#,
            path: &["x"],
            want: "{}",
        },
        Case {
            name: "last member's own trailing comment goes with it",
            doc: "{\n  \"a\": 1,\n  \"x\": 2 // about x\n}",
            path: &["x"],
            want: "{\n  \"a\": 1\n}",
        },
        Case {
            name: "CRLF last member",
            doc: "{\r\n  \"a\": 1,\r\n  // about x\r\n  \"x\": 2\r\n}\r\n",
            path: &["x"],
            want: "{\r\n  \"a\": 1\r\n}\r\n",
        },
        Case {
            name: "CRLF middle member",
            doc: "{\r\n  \"x\": 2,\r\n  \"a\": 1\r\n}",
            path: &["x"],
            want: "{\r\n  \"a\": 1\r\n}",
        },
        Case {
            name: "trailing comma after the last member",
            doc: "{\n  \"a\": 1,\n  \"x\": 2,\n}",
            path: &["x"],
            want: "{\n  \"a\": 1,\n}",
        },
        Case {
            name: "members on one line",
            doc: r#"{"a": 1, "x": "}{//", "b": 2}"#,
            path: &["x"],
            want: r#"{"a": 1, "b": 2}"#,
        },
        Case {
            name: "block comments and escaped quotes are skipped",
            doc: "{ /* \"x\": 0 */ \"k\\\"\": \"v\\\\\", \"x\": null }",
            path: &["x"],
            want: "{ /* \"x\": 0 */ \"k\\\"\": \"v\\\\\" }",
        },
        Case {
            name: "non-ASCII text around the member",
            doc: "{\n  // caf\u{e9} \u{2615}\n  \"n\": \"\u{e9}\",\n  \"x\": \"\u{2615}\"\n}",
            path: &["x"],
            want: "{\n  // caf\u{e9} \u{2615}\n  \"n\": \"\u{e9}\"\n}",
        },
    ];
    for c in cases {
        let (got, removed) =
            remove_member(c.doc, c.path).unwrap_or_else(|e| panic!("{}: {e}", c.name));
        assert!(removed, "{}: not removed", c.name);
        assert_eq!(got, c.want, "{}", c.name);
    }
}

#[test]
fn a_member_that_is_not_there_changes_nothing() {
    let doc = r#"{"mcp": {"servers": {"a": 1}}, "x": 2}"#;
    for path in [&["mcp", "servers", "x"][..], &["nope", "x"], &["x", "y"]] {
        let (got, removed) = remove_member(doc, path).unwrap();
        assert!(!removed, "{path:?}");
        assert_eq!(got, doc, "{path:?}");
    }
    assert!(remove_member(doc, &[]).is_err());
}

#[test]
fn a_document_that_does_not_read_is_refused_unchanged() {
    for doc in [
        r#"{"a": 1"#,
        r#"{"a": "unterminated}"#,
        "[1, 2]",
        r#"{"a": 1} trailing"#,
        r#"{"a": 1 /* open"#,
        // Listed twice: removing one would leave the other, so it is refused.
        r#"{"x": 1, "x": 2}"#,
    ] {
        assert!(remove_member(doc, &["x"]).is_err(), "{doc:?}");
    }
}

#[test]
fn a_real_opencode_config_loses_only_the_entry_and_its_comment() {
    // Shaped like a real ~/.config/opencode/opencode.jsonc.
    let doc = r#"{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    // A remote server, with a comment.
    "pagerduty": {
      "type": "remote",
      "url": "https://mcp.example.com/mcp",
      "headers": {
        "Authorization": "Token token={file:~/.config/x/api-key}"
      }
    },
    "servers": {
      // Vitruvian Desktop Relay MCP: status and control for the Mac connector.
      "vitruvian-desktop-relay-mcp": {
        "type": "local",
        "command": ["/Users/me/.local/share/vrelay/vrelay", "mcp"]
      },
      "scrapling": {
        "type": "local",
        "command": ["/bin/scrapling", "mcp"]
      }
    }
  }
}
"#;
    let (got, removed) =
        remove_member(doc, &["mcp", "servers", "vitruvian-desktop-relay-mcp"]).unwrap();
    assert!(removed);
    assert!(
        !got.contains("vrelay") && !got.contains("Vitruvian Desktop Relay"),
        "{got}"
    );
    for keep in [
        "// A remote server, with a comment.",
        "\"scrapling\"",
        "\"pagerduty\"",
        "{file:~/.config/x/api-key}",
    ] {
        assert!(got.contains(keep), "lost {keep:?}:\n{got}");
    }
    let entry = "      // Vitruvian Desktop Relay MCP: status and control for the Mac connector.\n      \"vitruvian-desktop-relay-mcp\": {\n        \"type\": \"local\",\n        \"command\": [\"/Users/me/.local/share/vrelay/vrelay\", \"mcp\"]\n      },\n";
    assert_eq!(
        got,
        doc.replacen(entry, "", 1),
        "more than the entry changed"
    );
}

// ------------------------------------------------------------- put_member

use crate::jsonc::{has_member, member_value, put_member, Put};

fn put(doc: &str, parents: &[&str], key: &str, v: serde_json::Value) -> (String, Put) {
    put_member(doc, parents, key, &v).unwrap_or_else(|e| panic!("{doc:?}: {e}"))
}

#[test]
fn put_member_adds_after_the_last_member_in_the_documents_own_style() {
    let v = serde_json::json!({"command": "/x", "args": ["mcp"]});
    let (got, how) = put(
        "{\n  \"mcpServers\": {\n    \"a\": 1\n  }\n}\n",
        &["mcpServers"],
        "n",
        v.clone(),
    );
    assert_eq!(how, Put::Added);
    assert_eq!(
        got,
        "{\n  \"mcpServers\": {\n    \"a\": 1,\n    \"n\": {\n      \"args\": [\n        \"mcp\"\n      ],\n      \"command\": \"/x\"\n    }\n  }\n}\n"
    );
    // A comment ending the last line stays on that line; a trailing comma stays the style.
    let (got, _) = put(
        "{\n  \"s\": {\n    \"a\": 1 // note\n  }\n}",
        &["s"],
        "n",
        serde_json::json!(2),
    );
    assert_eq!(
        got,
        "{\n  \"s\": {\n    \"a\": 1, // note\n    \"n\": 2\n  }\n}"
    );
    let (got, _) = put(
        "{\n  \"s\": {\n    \"a\": 1, // note\n  }\n}",
        &["s"],
        "n",
        serde_json::json!(2),
    );
    assert_eq!(
        got,
        "{\n  \"s\": {\n    \"a\": 1, // note\n    \"n\": 2,\n  }\n}"
    );
    // Members on one line stay on one line.
    let (got, _) = put(
        "{\"s\": {\"a\": 1}}",
        &["s"],
        "n",
        serde_json::json!({"b": [1]}),
    );
    assert_eq!(got, "{\"s\": {\"a\": 1, \"n\": {\"b\":[1]}}}");
}

#[test]
fn put_member_makes_the_objects_that_are_missing() {
    let (got, how) = put(
        "{\n  \"theme\": \"dark\"\n}\n",
        &["mcpServers"],
        "n",
        serde_json::json!(1),
    );
    assert_eq!(how, Put::Added);
    assert_eq!(
        got,
        "{\n  \"theme\": \"dark\",\n  \"mcpServers\": {\n    \"n\": 1\n  }\n}\n"
    );
    let (got, _) = put("{}", &["a", "b"], "n", serde_json::json!(1));
    assert_eq!(
        got,
        "{\n  \"a\": {\n    \"b\": {\n      \"n\": 1\n    }\n  }\n}"
    );
    // An empty document is a new one.
    let (got, _) = put("", &["mcpServers"], "n", serde_json::json!(1));
    assert_eq!(got, "{\n  \"mcpServers\": {\n    \"n\": 1\n  }\n}\n");
    // An empty object that has a comment keeps it.
    let (got, _) = put(
        "{\n  \"s\": {\n    // mine\n  }\n}",
        &["s"],
        "n",
        serde_json::json!(1),
    );
    assert!(got.contains("// mine") && got.contains("\"n\": 1"), "{got}");
    assert!(has_member(&got, &["s", "n"]).unwrap());
}

#[test]
fn put_member_replaces_only_the_value_and_knows_when_nothing_changes() {
    let doc = "{\n  \"s\": {\n    \"n\": {\"a\": 1}, // keep\n    \"z\": 2\n  }\n}\n";
    let (got, how) = put(doc, &["s"], "n", serde_json::json!({"a": 1}));
    assert_eq!((how, got.as_str()), (Put::Unchanged, doc));
    let (got, how) = put(doc, &["s"], "n", serde_json::json!(5));
    assert_eq!(how, Put::Replaced);
    assert_eq!(
        got,
        "{\n  \"s\": {\n    \"n\": 5, // keep\n    \"z\": 2\n  }\n}\n"
    );
    assert_eq!(
        member_value(doc, &["s", "z"]).unwrap(),
        Some(serde_json::json!(2))
    );
    assert_eq!(member_value(doc, &["s", "q"]).unwrap(), None);
    assert_eq!(member_value(doc, &["q", "z"]).unwrap(), None);
}

#[test]
fn put_member_refuses_what_it_cannot_edit_and_changes_nothing() {
    for doc in ["{\"a\": ", "[1]", "{\"s\": []}", "{\"s\": 3}"] {
        assert!(
            put_member(doc, &["s"], "n", &serde_json::json!(1)).is_err(),
            "{doc:?}"
        );
    }
    assert!(has_member("{\"a\": ", &["a"]).is_err());
}

#[test]
fn a_member_value_with_comments_and_trailing_commas_is_read() {
    let doc = r#"{
  // mine
  "mcp": {
    "srv": {
      "type": "local", // note, with a "quoted // thing" in it
      "command": ["node", "/me/a//b.js",], /* trailing */
    },
  },
}"#;
    let v = member_value(doc, &["mcp", "srv"]).unwrap().unwrap();
    assert_eq!(v["type"], "local");
    assert_eq!(v["command"], serde_json::json!(["node", "/me/a//b.js"]));
    assert!(has_member(doc, &["mcp", "srv"]).unwrap());
}

#[test]
fn strip_jsonc_leaves_strings_alone_and_takes_out_only_what_is_not_json() {
    assert_eq!(
        strip_jsonc(r#"{"a": "x // y /* z */", }"#),
        r#"{"a": "x // y /* z */" }"#
    );
    assert_eq!(strip_jsonc("[1, 2, /* c */ ]").replace(' ', ""), "[1,2]");
    assert_eq!(strip_jsonc("[1,\n // gone\n 2]"), "[1,\n \n 2]");
    // An escaped quote does not end the string, and a comma inside one stays.
    assert_eq!(strip_jsonc(r#"["a\",]", ]"#), r#"["a\",]" ]"#);
    // Plain JSON comes back unchanged.
    let plain = r#"{"a": [1, 2, {"b": null}], "c": "d"}"#;
    assert_eq!(strip_jsonc(plain), plain);
}

#[test]
fn a_value_that_is_still_not_json_is_none_but_the_member_is_there() {
    let doc = r#"{"mcp": {"srv": {"command": [ @@@ ]}}}"#;
    assert_eq!(member_value(doc, &["mcp", "srv"]).unwrap(), None);
}

#[test]
fn a_byte_order_mark_at_the_start_is_read_past_and_kept_by_an_edit() {
    let doc = "\u{feff}{\n  // mine\n  \"mcp\": {\"a\": {\"x\": 1}, \"b\": 2}\n}\n";
    assert_eq!(crate::jsonc::check(doc), Ok(()));
    assert_eq!(has_member(doc, &["mcp", "a"]), Ok(true));
    assert_eq!(
        member_value(doc, &["mcp", "a"]),
        Ok(Some(serde_json::json!({"x": 1})))
    );
    let (out, removed) = remove_member(doc, &["mcp", "a"]).unwrap();
    assert!(removed);
    assert!(out.starts_with('\u{feff}'), "the mark was taken out");
    assert!(out.contains("// mine") && !out.contains("\"a\""), "{out}");
    let (out, _) = put(doc, &["mcp"], "c", serde_json::json!(3));
    assert!(out.starts_with('\u{feff}'));
    assert_eq!(
        member_value(&out, &["mcp", "c"]),
        Ok(Some(serde_json::json!(3)))
    );
    // Not a mark in the middle, and not a second one.
    assert!(crate::jsonc::check("{\"a\": 1}\u{feff}").is_err());
    assert!(crate::jsonc::check("\u{feff}\u{feff}{}").is_err());
}
