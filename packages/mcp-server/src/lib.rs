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

//! The JSON-RPC 2.0 and MCP plumbing every Vitruvian MCP server repeats:
//! the standard error codes, method names, protocol-version agreement, the
//! response envelopes, and newline-framed stdio (see [`stdio`]).
//!
//! Standard library only, and no JSON type in the public API. Each server
//! keeps its own JSON library (serde_json from its own crate hub, or its own
//! parser) and hands this crate already-serialized JSON text, so one build of
//! this crate links into every server whatever crate hub it uses.

pub mod stdio;

use std::fmt::Write as _;

/// The `jsonrpc` member every request and response carries.
pub const JSONRPC_VERSION: &str = "2.0";

/// Invalid JSON was received.
pub const PARSE_ERROR: i64 = -32700;
/// The JSON is not a valid request object.
pub const INVALID_REQUEST: i64 = -32600;
/// The method does not exist or is not offered.
pub const METHOD_NOT_FOUND: i64 = -32601;
/// Invalid method parameters.
pub const INVALID_PARAMS: i64 = -32602;
/// Internal JSON-RPC error.
pub const INTERNAL_ERROR: i64 = -32603;

/// An MCP method name, sorted into the ones servers handle by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method<'a> {
    /// `initialize`: agree a protocol version and describe the server.
    Initialize,
    /// `notifications/initialized`: the client's go-ahead (no reply).
    Initialized,
    /// `ping`: answered with an empty object.
    Ping,
    /// `tools/list`.
    ToolsList,
    /// `tools/call`.
    ToolsCall,
    /// `resources/list`.
    ResourcesList,
    /// `resources/read`.
    ResourcesRead,
    /// Anything else, as sent.
    Other(&'a str),
}

impl<'a> Method<'a> {
    /// Sorts a method name. Unknown names come back as [`Method::Other`].
    pub fn parse(name: &'a str) -> Method<'a> {
        match name {
            "initialize" => Method::Initialize,
            "notifications/initialized" => Method::Initialized,
            "ping" => Method::Ping,
            "tools/list" => Method::ToolsList,
            "tools/call" => Method::ToolsCall,
            "resources/list" => Method::ResourcesList,
            "resources/read" => Method::ResourcesRead,
            other => Method::Other(other),
        }
    }

    /// The method's wire name.
    pub fn as_str(&self) -> &'a str {
        match self {
            Method::Initialize => "initialize",
            Method::Initialized => "notifications/initialized",
            Method::Ping => "ping",
            Method::ToolsList => "tools/list",
            Method::ToolsCall => "tools/call",
            Method::ResourcesList => "resources/list",
            Method::ResourcesRead => "resources/read",
            Method::Other(name) => name,
        }
    }

    /// Whether this is a notification by name (`notifications/...`), which
    /// never gets a reply.
    pub fn is_notification(&self) -> bool {
        self.as_str().starts_with("notifications/")
    }
}

/// The protocol version to answer `initialize` with: the one the client
/// asked for when this server speaks it, otherwise this server's preferred
/// one, `supported[0]`.
///
/// # Panics
///
/// When `supported` is empty: a server must speak at least one version.
pub fn negotiate_version<'a>(asked: Option<&str>, supported: &[&'a str]) -> &'a str {
    asked
        .and_then(|a| supported.iter().copied().find(|s| *s == a))
        .unwrap_or(supported[0])
}

/// Appends `s` to `out` as a quoted JSON string. Escapes exactly what
/// serde_json does: `"`, `\`, the short control escapes, and every other
/// control character as a lowercase `\u00xx`.
pub fn write_escaped_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0C' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// `s` as a quoted JSON string.
pub fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    write_escaped_str(&mut out, s);
    out
}

/// A success response, compact, members in the order serde_json and the
/// servers' own builders write them: `{"jsonrpc":"2.0","id":ID,"result":R}`.
/// `id_json` and `result_json` are already-serialized JSON.
pub fn result_envelope(id_json: &str, result_json: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":{id_json},"result":{result_json}}}"#)
}

/// An error response:
/// `{"jsonrpc":"2.0","id":ID,"error":{"code":C,"message":M}}`.
/// `id_json` is already-serialized JSON (`null` when the id is unknown).
pub fn error_envelope(id_json: &str, code: i64, message: &str) -> String {
    let mut out = format!(r#"{{"jsonrpc":"2.0","id":{id_json},"error":{{"code":{code},"message":"#);
    write_escaped_str(&mut out, message);
    out.push_str("}}");
    out
}

/// Whether a message is a JSON-RPC batch (an array), judged by its first
/// non-blank character. MCP since 2025-06-18 drops batches, so servers turn
/// them away before parsing.
pub fn is_batch(message: &str) -> bool {
    message.trim_start().starts_with('[')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_are_the_json_rpc_ones() {
        assert_eq!(PARSE_ERROR, -32700);
        assert_eq!(INVALID_REQUEST, -32600);
        assert_eq!(METHOD_NOT_FOUND, -32601);
        assert_eq!(INVALID_PARAMS, -32602);
        assert_eq!(INTERNAL_ERROR, -32603);
        assert_eq!(JSONRPC_VERSION, "2.0");
    }

    #[test]
    fn methods_round_trip_through_their_names() {
        for name in [
            "initialize",
            "notifications/initialized",
            "ping",
            "tools/list",
            "tools/call",
            "resources/list",
            "resources/read",
            "server/discover",
            "",
        ] {
            assert_eq!(Method::parse(name).as_str(), name);
        }
        assert_eq!(Method::parse("initialize"), Method::Initialize);
        assert_eq!(
            Method::parse("notifications/initialized"),
            Method::Initialized
        );
        assert_eq!(Method::parse("ping"), Method::Ping);
        assert_eq!(Method::parse("tools/list"), Method::ToolsList);
        assert_eq!(Method::parse("tools/call"), Method::ToolsCall);
        assert_eq!(Method::parse("resources/list"), Method::ResourcesList);
        assert_eq!(Method::parse("resources/read"), Method::ResourcesRead);
        assert_eq!(Method::parse("Tools/List"), Method::Other("Tools/List"));
    }

    #[test]
    fn notifications_are_told_apart_by_name() {
        assert!(Method::Initialized.is_notification());
        assert!(Method::parse("notifications/cancelled").is_notification());
        assert!(!Method::Ping.is_notification());
        assert!(!Method::parse("tools/call").is_notification());
    }

    #[test]
    fn initialize_agrees_a_spoken_version_or_offers_ours() {
        let ours = ["2025-06-18", "2025-03-26", "2024-11-05"];
        assert_eq!(negotiate_version(Some("2025-03-26"), &ours), "2025-03-26");
        assert_eq!(negotiate_version(Some("2024-11-05"), &ours), "2024-11-05");
        assert_eq!(negotiate_version(Some("1999-01-01"), &ours), "2025-06-18");
        assert_eq!(negotiate_version(None, &ours), "2025-06-18");
        assert_eq!(negotiate_version(Some(""), &ours), "2025-06-18");
    }

    #[test]
    #[should_panic]
    fn a_server_must_speak_some_version() {
        negotiate_version(Some("2025-06-18"), &[]);
    }

    #[test]
    fn strings_escape_like_serde_json() {
        assert_eq!(escape_json_str("plain"), r#""plain""#);
        assert_eq!(escape_json_str(r#"a"b\c"#), r#""a\"b\\c""#);
        assert_eq!(escape_json_str("\u{8}\u{c}\n\r\t"), r#""\b\f\n\r\t""#);
        assert_eq!(escape_json_str("\u{1}\u{1f}"), r#""\u0001\u001f""#);
        // Not escaped: DEL, slash, and anything past ASCII.
        assert_eq!(escape_json_str("\u{7f}/é😀"), "\"\u{7f}/é😀\"");
    }

    #[test]
    fn a_result_envelope_wraps_serialized_json() {
        assert_eq!(
            result_envelope("1", "{}"),
            r#"{"jsonrpc":"2.0","id":1,"result":{}}"#
        );
        assert_eq!(
            result_envelope(r#""a""#, r#"{"tools":[]}"#),
            r#"{"jsonrpc":"2.0","id":"a","result":{"tools":[]}}"#
        );
    }

    #[test]
    fn an_error_envelope_escapes_its_message() {
        assert_eq!(
            error_envelope("null", PARSE_ERROR, "invalid JSON"),
            r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"invalid JSON"}}"#
        );
        assert_eq!(
            error_envelope("7", METHOD_NOT_FOUND, "unknown method \"x\"\n"),
            r#"{"jsonrpc":"2.0","id":7,"error":{"code":-32601,"message":"unknown method \"x\"\n"}}"#
        );
    }

    #[test]
    fn batches_are_spotted_before_parsing() {
        assert!(is_batch("[]"));
        assert!(is_batch("  \t[{\"jsonrpc\":\"2.0\"}]"));
        assert!(!is_batch(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#));
        assert!(!is_batch(""));
        assert!(!is_batch("   "));
    }
}
