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

//! JSON frames spoken between the relay server and the `vrelay` connector.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Protocol version spoken on `/connect`. Both ends must match.
///
/// It changes only for a break an old peer cannot live with. A frame or field
/// an old peer can ignore is added without bumping it, and a peer that
/// understands it says so in its `hello` `features` ([`FEATURE_READ_RESOURCE`]):
/// the relay refuses a connector whose number differs, so a bump would lock
/// out every connector (or relay) not yet updated.
pub const PROTOCOL: u32 = 2;
/// A `hello` feature: the connector answers `read_resource` with
/// `resource_result`. The relay sends that frame only to a connector that
/// lists it (an older one would log "bad frame" and never answer).
pub const FEATURE_READ_RESOURCE: &str = "read_resource";
/// Longest `platform` text the relay keeps from a `hello`, in characters.
pub const PLATFORM_MAX_CHARS: usize = 64;
/// Largest frame either side will send or accept. Both ends also set
/// tokio-tungstenite's `max_message_size` and `max_frame_size` to this.
pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
/// Each side pings this often when idle.
pub const PING_SECS: u64 = 20;
/// Ping interval while a call is in flight.
pub const IN_CALL_PING_SECS: u64 = 2;
/// This many unanswered pings means the link is dead.
pub const MAX_MISSED_PINGS: u32 = 3;
/// The longest a tool call may take (the `deadline_ms` the relay sends). The
/// connector never waits longer for one, whatever a frame says. Under the
/// ~100 s a Cloudflare tunnel holds a request whose answer has not started
/// (the relay answers `tools/call` as one JSON body), so a slow call fails
/// with the relay's own message, not a 524; the 60 s "ask first" dialog
/// fits inside (ruling R16; streamed answers with keep-alives would lift it).
pub const CALL_BUDGET_SECS: u64 = 90;
/// How long the relay waits for the connector's `ack` after sending a `call`.
pub const ACK_SECS: u64 = 5;
/// How long the relay waits on an approval dialog (`pending`) before
/// replying with a `check_request` handle (and how long each `check_request`
/// waits).
pub const APPROVAL_REPLY_SECS: u64 = 10;
/// How long a call the AI app stopped waiting for (its HTTP request ended)
/// can still be rejoined by an identical request, from when it was made.
pub const REJOIN_WINDOW_SECS: u64 = 120;
/// How long the relay keeps the result of a call whose answer the AI app did
/// not take (a `check_request` can still fetch it), from when it finished.
pub const PARKED_RESULT_SECS: u64 = 300;
/// How long in-flight calls and open approval dialogs survive a dropped
/// link while the connector reconnects.
pub const RECONNECT_GRACE_SECS: u64 = 10;

#[derive(Debug)]
pub enum FrameError {
    /// The frame is over `MAX_FRAME_BYTES` (carries its size).
    TooLarge(usize),
    Json(serde_json::Error),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FrameError::TooLarge(n) => {
                write!(
                    f,
                    "frame of {n} bytes is over the {MAX_FRAME_BYTES} byte limit"
                )
            }
            FrameError::Json(e) => write!(f, "bad frame: {e}"),
        }
    }
}

impl std::error::Error for FrameError {}

impl From<serde_json::Error> for FrameError {
    fn from(e: serde_json::Error) -> Self {
        FrameError::Json(e)
    }
}

/// A tool as MCP names it, so a `desktop-commander` tool passes through unchanged.
///
/// The fields after `input_schema` are carried as the server sent them and
/// are left out of the frame when it sent none. `_meta` is what names a
/// tool's panel (`_meta.ui.resourceUri`, an MCP App). A peer built before
/// they existed ignores them in a frame it reads.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<Value>,
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Value>,
    #[serde(
        default,
        rename = "outputSchema",
        skip_serializing_if = "Option::is_none"
    )]
    pub output_schema: Option<Value>,
}

impl ToolDef {
    /// The panel this tool opens, if it names one: the `ui://` address in
    /// `_meta.ui.resourceUri` (the older `_meta["ui/resourceUri"]` is read
    /// too). `None` for a tool with no panel or an address that is not
    /// `ui://`.
    pub fn panel_uri(&self) -> Option<&str> {
        let meta = self.meta.as_ref()?;
        meta.get("ui")
            .and_then(|u| u.get("resourceUri"))
            .or_else(|| meta.get("ui/resourceUri"))
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("ui://") && u.len() > "ui://".len())
    }

    /// True for a tool only a panel calls (MCP Apps: `_meta.ui.visibility`
    /// lists `app` and not `model`, as desktop-commander 0.3.6's
    /// `prepare_reviewed_call` and `approve_reviewed_call` do). A tool that
    /// says nothing about visibility is for the model too.
    pub fn is_app_only(&self) -> bool {
        let Some(vis) = self
            .meta
            .as_ref()
            .and_then(|m| m.get("ui"))
            .and_then(|u| u.get("visibility"))
            .and_then(Value::as_array)
        else {
            return false;
        };
        let names = |n: &str| vis.iter().any(|v| v.as_str() == Some(n));
        names("app") && !names("model")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub device_id: String,
    pub connector_version: String,
    pub protocol: u32,
    pub ts: u64,
    pub sig: String,
    pub tools: Vec<ToolDef>,
    /// The computer's system, for the relay's `list_devices` ("macOS 27.3,
    /// arm64"). Informational only: never used to decide anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// What this connector can do beyond the base protocol
    /// ([`FEATURE_READ_RESOURCE`]). Empty from a connector that predates it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub call_id: String,
    pub tool: String,
    pub arguments: Value,
    /// A duration from when the frame is sent, not a clock time (the two
    /// machines' clocks may differ). The relay sets it as it writes the
    /// frame: what is left of its own wait, less an allowance for the frame
    /// to arrive, so the device stops waiting before the relay does.
    pub deadline_ms: u64,
}

/// The relay asks the computer for one resource (a tool's panel).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadResource {
    /// Tells this read from the calls and from other reads.
    pub call_id: String,
    pub uri: String,
    /// A duration from when the frame is sent, as in [`Call`].
    pub deadline_ms: u64,
}

/// The computer's answer to a [`ReadResource`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResourceResult {
    pub call_id: String,
    /// The MCP `contents` array, as the server returned it. When `is_error`,
    /// a JSON string saying why.
    pub contents: Value,
    pub is_error: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallResult {
    pub call_id: String,
    pub content: Value,
    pub is_error: bool,
    pub truncated: bool,
    /// The tool's `structuredContent` object, when it sent one. Tool panels
    /// (MCP Apps) read their data from here. Absent from the frame when
    /// `None`, so older relays and connectors still understand each other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_content: Option<Value>,
    /// The tool's `_meta` object, when it sent one. Same rules as
    /// `structured_content`. May hold a one-time approval code: never log it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Value>,
}

/// Connector to relay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToRelay {
    Hello(Hello),
    /// Received the call frame; waiting for `Start` before running it.
    Ack {
        call_id: String,
    },
    /// An approval dialog is open on the computer for this call.
    Pending {
        call_id: String,
    },
    Result(CallResult),
    /// The answer to `read_resource`.
    ResourceResult(ResourceResult),
    ToolsChanged {
        tools: Vec<ToolDef>,
    },
    Ping {
        n: u64,
    },
    Pong {
        n: u64,
    },
}

/// Relay to connector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToConnector {
    Welcome {
        device_id: String,
    },
    Reject {
        reason: String,
    },
    Call(Call),
    /// The relay is still waiting; the connector may start the call.
    Start {
        call_id: String,
    },
    Cancel {
        call_id: String,
    },
    /// Read one resource (a panel) and answer with `resource_result`. Sent
    /// only to a connector whose `hello` lists [`FEATURE_READ_RESOURCE`].
    ReadResource(ReadResource),
    /// The relay has accepted the call's result; the connector may drop it.
    ResultAck {
        call_id: String,
    },
    Ping {
        n: u64,
    },
    Pong {
        n: u64,
    },
}

/// Lowercase hex, two digits a byte: ids, digests, keys on disk.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// The bytes the device key signs. Binding the token hash stops a signature
/// being replayed with a different token.
pub fn hello_message(device_id: &str, ts: u64, token_sha256_hex: &str) -> String {
    format!("vrelay-hello-v2\n{device_id}\n{ts}\n{token_sha256_hex}")
}

/// Serialise a frame; refuses one whose encoded form is over `MAX_FRAME_BYTES`.
///
/// The whole frame is serialised before its size is checked, so a frame
/// far over the limit costs its full size in memory once before it is
/// refused. Callers keep what they send near the limit first (the
/// connector cuts tool output to fit, `bridge::fit_to_frame`; the relay
/// caps an MCP body at `MAX_MCP_BODY_BYTES`).
pub fn encode<T: Serialize>(frame: &T) -> Result<String, FrameError> {
    let s = serde_json::to_string(frame)?;
    if s.len() > MAX_FRAME_BYTES {
        return Err(FrameError::TooLarge(s.len()));
    }
    Ok(s)
}

fn decode<T: for<'a> Deserialize<'a>>(s: &str) -> Result<T, FrameError> {
    if s.len() > MAX_FRAME_BYTES {
        return Err(FrameError::TooLarge(s.len()));
    }
    Ok(serde_json::from_str(s)?)
}

pub fn decode_to_relay(s: &str) -> Result<ToRelay, FrameError> {
    decode(s)
}

pub fn decode_to_connector(s: &str) -> Result<ToConnector, FrameError> {
    decode(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool() -> ToolDef {
        ToolDef {
            name: "read_file".into(),
            description: "Read a file".into(),
            input_schema: json!({"type": "object", "properties": {"path": {"type": "string"}}}),
            ..Default::default()
        }
    }

    fn panel_tool() -> ToolDef {
        ToolDef {
            name: "review_device_call".into(),
            description: "Open the review".into(),
            input_schema: json!({"type": "object"}),
            title: Some("Review".into()),
            annotations: Some(json!({"readOnlyHint": true})),
            meta: Some(json!({"ui": {"resourceUri": "ui://desktop-commander/review"}})),
            output_schema: Some(json!({"type": "object"})),
        }
    }

    #[test]
    fn round_trips_every_frame() {
        let to_relay = vec![
            ToRelay::Hello(Hello {
                device_id: "d1".into(),
                connector_version: "0.1.0".into(),
                protocol: PROTOCOL,
                ts: 1_700_000_000,
                sig: "abcd".into(),
                tools: vec![tool()],
                platform: Some("macOS 27.3, arm64".into()),
                features: vec![FEATURE_READ_RESOURCE.into()],
            }),
            ToRelay::ResourceResult(ResourceResult {
                call_id: "r1".into(),
                contents: json!([{"uri": "ui://x/y", "mimeType": "text/html;profile=mcp-app", "text": "<p>hi</p>"}]),
                is_error: false,
            }),
            ToRelay::Result(CallResult {
                call_id: "c1".into(),
                content: json!([{"type": "text", "text": "hi"}]),
                is_error: false,
                truncated: true,
                structured_content: None,
                meta: None,
            }),
            ToRelay::ToolsChanged {
                tools: vec![tool()],
            },
            ToRelay::Ack {
                call_id: "c1".into(),
            },
            ToRelay::Pending {
                call_id: "c1".into(),
            },
            ToRelay::Ping { n: 1 },
            ToRelay::Pong { n: 2 },
        ];
        for f in to_relay {
            let s = encode(&f).unwrap();
            assert_eq!(decode_to_relay(&s).unwrap(), f);
        }
        let to_connector = vec![
            ToConnector::Welcome {
                device_id: "d1".into(),
            },
            ToConnector::Reject {
                reason: "bad sig".into(),
            },
            ToConnector::Call(Call {
                call_id: "c1".into(),
                tool: "read_file".into(),
                arguments: json!({"path": "/tmp/x"}),
                deadline_ms: 90_000,
            }),
            ToConnector::Cancel {
                call_id: "c1".into(),
            },
            ToConnector::ReadResource(ReadResource {
                call_id: "r1".into(),
                uri: "ui://x/y".into(),
                deadline_ms: 30_000,
            }),
            ToConnector::Start {
                call_id: "c1".into(),
            },
            ToConnector::ResultAck {
                call_id: "c1".into(),
            },
            ToConnector::Ping { n: 3 },
            ToConnector::Pong { n: 4 },
        ];
        for f in to_connector {
            let s = encode(&f).unwrap();
            assert_eq!(decode_to_connector(&s).unwrap(), f);
        }
    }

    #[test]
    fn v2_frames_round_trip() {
        for (frame, wire) in [
            (
                ToRelay::Ack {
                    call_id: "c1".into(),
                },
                r#"{"type":"ack","call_id":"c1"}"#,
            ),
            (
                ToRelay::Pending {
                    call_id: "c1".into(),
                },
                r#"{"type":"pending","call_id":"c1"}"#,
            ),
        ] {
            let encoded = encode(&frame).unwrap();
            assert_eq!(encoded, wire);
            assert_eq!(decode_to_relay(&encoded).unwrap(), frame);
        }

        for (frame, wire) in [
            (
                ToConnector::Start {
                    call_id: "c1".into(),
                },
                r#"{"type":"start","call_id":"c1"}"#,
            ),
            (
                ToConnector::ResultAck {
                    call_id: "c1".into(),
                },
                r#"{"type":"result_ack","call_id":"c1"}"#,
            ),
        ] {
            let encoded = encode(&frame).unwrap();
            assert_eq!(encoded, wire);
            assert_eq!(decode_to_connector(&encoded).unwrap(), frame);
        }
    }

    #[test]
    fn frames_carry_a_snake_case_type_tag() {
        let s = encode(&ToRelay::ToolsChanged { tools: vec![] }).unwrap();
        assert!(s.contains(r#""type":"tools_changed""#), "{s}");
    }

    #[test]
    fn rejects_unknown_type() {
        assert!(decode_to_relay(r#"{"type":"nope"}"#).is_err());
        assert!(decode_to_connector(r#"{"type":"nope"}"#).is_err());
        assert!(decode_to_relay("not json").is_err());
    }

    #[test]
    fn encode_refuses_oversized_frame() {
        // The input is shorter than the limit; the encoded frame (with the
        // type tag and field names) is not.
        let text = "x".repeat(MAX_FRAME_BYTES - 10);
        let frame = ToRelay::Result(CallResult {
            call_id: "c".into(),
            content: json!(text),
            is_error: false,
            truncated: false,
            structured_content: None,
            meta: None,
        });
        assert!(matches!(encode(&frame), Err(FrameError::TooLarge(_))));
    }

    #[test]
    fn decode_refuses_oversized_frame() {
        let big = format!(
            r#"{{"type":"ping","n":1,"pad":"{}"}}"#,
            "x".repeat(MAX_FRAME_BYTES)
        );
        assert!(matches!(
            decode_to_relay(&big),
            Err(FrameError::TooLarge(_))
        ));
        assert!(matches!(
            decode_to_connector(&big),
            Err(FrameError::TooLarge(_))
        ));
    }

    #[test]
    fn tool_def_uses_input_schema_wire_name() {
        let t: ToolDef = serde_json::from_str(
            r#"{"name":"n","description":"d","inputSchema":{"type":"object"}}"#,
        )
        .unwrap();
        assert_eq!(t.input_schema, json!({"type": "object"}));
        let out = serde_json::to_string(&t).unwrap();
        assert!(
            out.contains("inputSchema") && !out.contains("input_schema"),
            "{out}"
        );
    }

    #[test]
    fn a_tool_without_the_extra_fields_says_none_of_them() {
        let wire = serde_json::to_string(&tool()).unwrap();
        assert_eq!(
            wire,
            r#"{"name":"read_file","description":"Read a file","inputSchema":{"properties":{"path":{"type":"string"}},"type":"object"}}"#
        );
        for key in ["title", "annotations", "_meta", "outputSchema"] {
            assert!(!wire.contains(key), "{key} in {wire}");
        }
    }

    #[test]
    fn a_tools_extra_fields_keep_their_mcp_names_and_round_trip() {
        let t = panel_tool();
        let wire = serde_json::to_value(&t).unwrap();
        assert_eq!(wire["title"], "Review");
        assert_eq!(wire["annotations"]["readOnlyHint"], true);
        assert_eq!(
            wire["_meta"]["ui"]["resourceUri"],
            "ui://desktop-commander/review"
        );
        assert_eq!(wire["outputSchema"]["type"], "object");
        assert!(wire.get("meta").is_none() && wire.get("output_schema").is_none());
        assert_eq!(serde_json::from_value::<ToolDef>(wire).unwrap(), t);
    }

    #[test]
    fn a_tool_from_an_old_peer_parses_and_a_null_extra_is_none() {
        let t: ToolDef = serde_json::from_str(
            r#"{"name":"n","description":"d","inputSchema":{},"_meta":null,"title":null,"future":1}"#,
        )
        .unwrap();
        assert_eq!(t.meta, None);
        assert_eq!(t.title, None);
    }

    #[test]
    fn panel_uri_reads_the_modern_and_the_older_key_and_only_ui_addresses() {
        assert_eq!(
            panel_tool().panel_uri(),
            Some("ui://desktop-commander/review")
        );
        let older = ToolDef {
            meta: Some(json!({"ui/resourceUri": "ui://a/b"})),
            ..Default::default()
        };
        assert_eq!(older.panel_uri(), Some("ui://a/b"));
        for meta in [
            json!({"ui": {"visibility": ["app"]}}),
            json!({"ui": {"resourceUri": "https://evil.example/x"}}),
            json!({"ui": {"resourceUri": "ui://"}}),
            json!({"ui": {"resourceUri": 7}}),
            json!("ui://a/b"),
        ] {
            let t = ToolDef {
                meta: Some(meta.clone()),
                ..Default::default()
            };
            assert_eq!(t.panel_uri(), None, "{meta}");
        }
        assert_eq!(tool().panel_uri(), None);
    }

    #[test]
    fn app_only_means_visible_to_the_panel_and_not_the_model() {
        let with = |vis: Value| ToolDef {
            meta: Some(json!({"ui": {"visibility": vis}})),
            ..Default::default()
        };
        assert!(with(json!(["app"])).is_app_only());
        assert!(!with(json!(["model", "app"])).is_app_only());
        assert!(!with(json!(["model"])).is_app_only());
        assert!(!with(json!([])).is_app_only());
        assert!(!with(json!("app")).is_app_only());
        assert!(!panel_tool().is_app_only());
        assert!(!tool().is_app_only());
    }

    #[test]
    fn a_hello_from_before_platform_and_features_still_parses() {
        let old = r#"{"type":"hello","device_id":"d","connector_version":"1","protocol":2,"ts":1,"sig":"s","tools":[]}"#;
        let ToRelay::Hello(h) = decode_to_relay(old).unwrap() else {
            panic!("not a hello")
        };
        assert_eq!(h.platform, None);
        assert!(h.features.is_empty());
        // And it says nothing new when there is nothing to say, so an old
        // relay reads the same bytes it always did.
        let wire = encode(&ToRelay::Hello(h)).unwrap();
        assert!(
            !wire.contains("platform") && !wire.contains("features"),
            "{wire}"
        );
    }

    #[test]
    fn the_protocol_number_stays_so_an_old_relay_still_takes_a_new_connector() {
        // The relay refuses any other number (`check_hello`). Panels are
        // negotiated by `features`, not by a bump.
        assert_eq!(PROTOCOL, 2);
        assert_eq!(FEATURE_READ_RESOURCE, "read_resource");
    }

    #[test]
    fn the_panel_frames_have_stable_wire_forms() {
        let read = ToConnector::ReadResource(ReadResource {
            call_id: "r1".into(),
            uri: "ui://a/b".into(),
            deadline_ms: 5,
        });
        assert_eq!(
            encode(&read).unwrap(),
            r#"{"type":"read_resource","call_id":"r1","uri":"ui://a/b","deadline_ms":5}"#
        );
        let result = ToRelay::ResourceResult(ResourceResult {
            call_id: "r1".into(),
            contents: json!("nope"),
            is_error: true,
        });
        assert_eq!(
            encode(&result).unwrap(),
            r#"{"type":"resource_result","call_id":"r1","contents":"nope","is_error":true}"#
        );
    }

    #[test]
    fn hex_is_two_lowercase_digits_a_byte() {
        assert_eq!(hex(&[0x00, 0x0f, 0xa0, 0xff]), "000fa0ff");
        assert_eq!(hex(&[]), "");
    }

    #[test]
    fn hello_message_is_stable() {
        assert_eq!(
            hello_message("dev-1", 1700000000, "ab12"),
            "vrelay-hello-v2\ndev-1\n1700000000\nab12"
        );
    }

    #[test]
    fn hello_message_names_v2() {
        assert!(hello_message("dev-1", 1_700_000_000, "ab12").starts_with("vrelay-hello-v2\n"));
    }

    #[test]
    fn protocol_constants_are_pinned() {
        assert_eq!(PROTOCOL, 2);
        assert_eq!(ACK_SECS, 5);
        assert_eq!(APPROVAL_REPLY_SECS, 10);
        assert_eq!(REJOIN_WINDOW_SECS, 120);
        assert_eq!(PARKED_RESULT_SECS, 300);
        assert_eq!(RECONNECT_GRACE_SECS, 10);
        assert_eq!(MAX_FRAME_BYTES, 4 * 1024 * 1024);
        assert_eq!(PING_SECS, 20);
        assert_eq!(IN_CALL_PING_SECS, 2);
        assert_eq!(MAX_MISSED_PINGS, 3);
        // Ruling R16: under the ~100 s Cloudflare gives an origin that sends
        // nothing (the answer is one JSON body, sent at the end), with the
        // connector's 60 s dialog inside it.
        assert_eq!(CALL_BUDGET_SECS, 90);
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let f = decode_to_connector(
            r#"{"type":"call","call_id":"c","tool":"t","arguments":{},"deadline_ms":5,"extra":1}"#,
        )
        .unwrap();
        assert_eq!(
            f,
            ToConnector::Call(Call {
                call_id: "c".into(),
                tool: "t".into(),
                arguments: json!({}),
                deadline_ms: 5,
            })
        );
        assert!(!encode(&f).unwrap().contains("extra"));
    }

    // A ping frame padded with whitespace to an exact byte length.
    fn ping_of_len(n: usize) -> String {
        let base = r#"{"type":"ping","n":1}"#;
        format!("{base}{}", " ".repeat(n - base.len()))
    }

    #[test]
    fn decode_accepts_exactly_max_and_refuses_one_over() {
        assert!(decode_to_relay(&ping_of_len(MAX_FRAME_BYTES)).is_ok());
        assert!(decode_to_connector(&ping_of_len(MAX_FRAME_BYTES)).is_ok());
        assert!(matches!(
            decode_to_relay(&ping_of_len(MAX_FRAME_BYTES + 1)),
            Err(FrameError::TooLarge(_))
        ));
        assert!(matches!(
            decode_to_connector(&ping_of_len(MAX_FRAME_BYTES + 1)),
            Err(FrameError::TooLarge(_))
        ));
    }

    #[test]
    fn call_result_without_panel_parts_encodes_as_before() {
        // A relay or connector from before these fields existed must see the
        // exact same bytes, so the keys are left out when there is nothing.
        let frame = ToRelay::Result(CallResult {
            call_id: "c1".into(),
            content: json!([{"type": "text", "text": "hi"}]),
            is_error: false,
            truncated: true,
            structured_content: None,
            meta: None,
        });
        assert_eq!(
            encode(&frame).unwrap(),
            r#"{"type":"result","call_id":"c1","content":[{"text":"hi","type":"text"}],"is_error":false,"truncated":true}"#
        );
    }

    #[test]
    fn call_result_from_an_older_peer_decodes_with_none() {
        let old =
            r#"{"type":"result","call_id":"c1","content":[],"is_error":false,"truncated":false}"#;
        let ToRelay::Result(r) = decode_to_relay(old).unwrap() else {
            panic!("expected a result frame");
        };
        assert_eq!(r.structured_content, None);
        assert_eq!(r.meta, None);
    }

    #[test]
    fn call_result_panel_parts_round_trip() {
        let frame = ToRelay::Result(CallResult {
            call_id: "c1".into(),
            content: json!([]),
            is_error: false,
            truncated: false,
            structured_content: Some(json!({"review": {"id": "r1"}})),
            meta: Some(json!({"desktop-commander/approval": "x"})),
        });
        let wire = encode(&frame).unwrap();
        assert!(wire.contains(r#""structured_content":{"review":{"id":"r1"}}"#));
        assert!(wire.contains(r#""meta":{"desktop-commander/approval":"x"}"#));
        assert_eq!(decode_to_relay(&wire).unwrap(), frame);
    }

    #[test]
    fn encode_accepts_exactly_max_and_refuses_one_over() {
        // Encoded size is the empty-text frame plus the text length.
        let frame = |len: usize| {
            ToRelay::Result(CallResult {
                call_id: "c".into(),
                content: json!("x".repeat(len)),
                is_error: false,
                truncated: false,
                structured_content: None,
                meta: None,
            })
        };
        let overhead = encode(&frame(0)).unwrap().len();
        let at_max = encode(&frame(MAX_FRAME_BYTES - overhead)).unwrap();
        assert_eq!(at_max.len(), MAX_FRAME_BYTES);
        assert!(matches!(
            encode(&frame(MAX_FRAME_BYTES - overhead + 1)),
            Err(FrameError::TooLarge(n)) if n == MAX_FRAME_BYTES + 1
        ));
    }
}
