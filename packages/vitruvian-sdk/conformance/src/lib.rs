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

//! Native Rust implementation of the Vitruvian SDK Conformance Validator
//! (`packages/vitruvian-sdk/conformance/conformance.py`).

pub mod cli;
pub mod json;
pub mod protocol;
pub mod pystr;
pub mod session;

pub use cli::{
    check, check_to, check_to_with_env, check_with_env, main_with_args, parse_args, resolve_folder,
    Options, ParseOutcome,
};
pub use protocol::{
    check_params, is_actions, is_block, is_chips, is_choice, is_count, is_equivalent, is_flag,
    is_id, is_image_preview, is_message, is_notice_tap, is_number, is_saved, is_since, is_state,
    is_text, is_tree, is_ui_text, is_whole, kind_of, misnamed, name_rule_broken, newer_than,
    notice_newer_than, Failure, MsgKind, ANSWER_SECONDS, EXIT_SECONDS, FEATURES,
    FIRST_ANSWER_SECONDS, HAS_HELP, INVALID_PARAMS, MAX_ACTIONS, MAX_BLOCKS, MAX_CHOICE_OPTIONS,
    MAX_CHOICE_VALUE, MAX_LINE_BYTES, MAX_NAME, MAX_STATUS_AFTER_REFUSAL, MAX_TIME_SCALE,
    MAX_TREE_BYTES, METHOD_NOT_FOUND, NEEDS_ID, NOT_IN_USES, STATES, TIME_SCALE_ENV, UNAVAILABLE,
    VERSIONS,
};
pub use protocol::{time_scale, time_scale_from};
pub use session::{an_older_app, an_older_app_with_env, Link, Run, TempDir, Transport};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::Value;
    use std::time::{Duration, Instant};

    #[test]
    fn test_message_images_and_previews() {
        let message = json::loads(
            r#"{"type": "message", "id": "m1", "text": "Look", "image": "data:image/png;base64,iVBORw0KGgo=", "imageAlt": "A chart"}"#,
        )
        .unwrap();
        assert!(is_message(&message));
        assert!(is_block(&message));
        let bad =
            json::loads(r#"{"type": "message", "text": "Look", "image": {"source": "a.png"}}"#)
                .unwrap();
        assert!(
            !is_message(&bad),
            "an image that is not a string is refused"
        );
        let bad_alt = json::loads(r#"{"type": "message", "text": "Look", "imageAlt": 3}"#).unwrap();
        assert!(
            !is_message(&bad_alt),
            "an imageAlt that is not text is refused"
        );

        assert!(is_image_preview(
            &json::loads(r#"{"source": "a.png", "title": "a.png", "caption": "Alice"}"#).unwrap()
        ));
        assert!(!is_image_preview(
            &json::loads(r#"{"title": "a.png"}"#).unwrap()
        ));
        assert!(!is_image_preview(&json::loads(r#""a.png""#).unwrap()));

        let tree = Value::Obj(vec![("blocks".into(), Value::Arr(vec![message]))]);
        let older: Vec<String> = ["ui.messages", "ui.messageMarkdown"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let said = newer_than(&tree, Some(&older), "chat").expect("an older app is warned");
        assert!(said.contains("ui.imagePreview"), "{}", said);
        let newer: Vec<String> = ["ui.messages", "ui.imagePreview"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(newer_than(&tree, Some(&newer), "chat"), None);
        assert!(FEATURES.contains(&"ui.imagePreview"));
    }

    #[test]
    fn test_a_notice_tap() {
        let tapped = json::loads(
            r#"{"jsonrpc": "2.0", "id": 1, "method": "notify/notice", "params": {"icon": "bell", "title": "Messages", "system": true, "tap": {"panel": "remote", "block": "open:1"}}}"#,
        )
        .unwrap();
        assert!(check_params(&tapped).is_ok());
        let half = json::loads(
            r#"{"jsonrpc": "2.0", "id": 1, "method": "notify/notice", "params": {"icon": "bell", "title": "x", "tap": {"panel": "remote"}}}"#,
        )
        .unwrap();
        assert!(check_params(&half).is_err(), "a tap names both");
        assert!(!is_notice_tap(&json::loads(r#""open:1""#).unwrap()));
        assert!(FEATURES.contains(&"notify.notice.tap"));

        struct Kept;
        impl Transport for Kept {
            fn send(&mut self, _message: &Value) -> Result<(), Failure> {
                Ok(())
            }
            fn receive(
                &mut self,
                _deadline: Instant,
                _seconds: u64,
                _leaving: bool,
            ) -> Result<Option<Value>, Failure> {
                Ok(None)
            }
        }
        let manifest = json::loads(r#"{"uses": ["notify"]}"#).unwrap();
        let older: Vec<String> = vec!["notify.notice".to_string()];
        let mut before = Run::new(Kept, &manifest, "/tmp/data", Some(older.clone()));
        let said = before
            .serve(&tapped, false)
            .expect_err("an app without notify.notice.tap is warned");
        assert!(said.0.contains("notify.notice.tap"), "{}", said.0);
        assert_eq!(
            notice_newer_than(tapped.get("params").unwrap(), Some(&older)),
            Some(said.0)
        );
        let mut now = Run::new(
            Kept,
            &manifest,
            "/tmp/data",
            Run::<Kept>::default_features(),
        );
        assert!(now.serve(&tapped, false).is_ok());
        let plain = json::loads(
            r#"{"jsonrpc": "2.0", "id": 2, "method": "notify/notice", "params": {"icon": "bell", "title": "Done"}}"#,
        )
        .unwrap();
        assert!(
            before.serve(&plain, false).is_ok(),
            "a notice without tap is fine"
        );
    }

    #[test]
    fn test_pystr_repr_and_bytes() {
        assert_eq!(pystr::repr_str("hello"), "'hello'");
        assert_eq!(pystr::repr_str("it's"), "\"it's\"");
        assert_eq!(pystr::repr_str("caf\u{00e9}"), "'caf\u{00e9}'");
        assert_eq!(pystr::repr_bytes(b"starting up\n"), "b'starting up\\n'");
    }

    #[test]
    fn test_json_roundtrip_and_py_eq() {
        let a = json::loads(r#"{"b": 1, "a": [true, 1.0, "ok"]}"#).unwrap();
        let b = json::loads(r#"{"a": [1, true, "ok"], "b": 1.0}"#).unwrap();
        assert!(json::py_eq(&a, &b));
        assert_eq!(a.py_repr(), "{'b': 1, 'a': [True, 1.0, 'ok']}");
        assert_eq!(a.dumps_compact(), r#"{"b":1,"a":[true,1.0,"ok"]}"#);
    }

    #[test]
    fn test_name_rules_and_misnamed() {
        assert_eq!(
            name_rule_broken("").as_deref(),
            Some("at least one character")
        );
        assert_eq!(
            name_rule_broken("installHook:claudeCode").as_deref(),
            Some("ASCII letters, digits, '.', '-' and '_' only")
        );
        assert_eq!(
            name_rule_broken("caf\u{00e9}").as_deref(),
            Some("ASCII letters, digits, '.', '-' and '_' only")
        );
        assert_eq!(
            name_rule_broken(&"a".repeat(129)).as_deref(),
            Some("at most 128 characters")
        );
        assert_eq!(
            name_rule_broken(".hooks").as_deref(),
            Some("no '.' at either end")
        );
        assert_eq!(
            name_rule_broken("hooks.").as_deref(),
            Some("no '.' at either end")
        );
        assert_eq!(
            name_rule_broken("hooks..claude").as_deref(),
            Some("no two '.' together")
        );
        for valid in [&"a".repeat(128), "install-hook.claude_code", "x", "0.1-b_2"] {
            assert_eq!(name_rule_broken(valid), None);
        }

        let bad_block_tree = json::loads(
            r#"{"blocks": [{"type": "toggle", "id": "installHook:claudeCode", "title": "Hook", "value": false}]}"#,
        )
        .unwrap();
        assert_eq!(
            misnamed(&bad_block_tree, "counter").as_deref(),
            Some("the page of counter has block id 'installHook:claudeCode', which is not a valid name (ASCII letters, digits, '.', '-' and '_' only): Vitruvian Atrium refuses the whole page")
        );

        let missing_row_id_tree = json::loads(
            r#"{"blocks": [{"type": "list", "id": "hooks", "rows": [{"title": "Claude Code"}]}]}"#,
        )
        .unwrap();
        assert_eq!(
            misnamed(&missing_row_id_tree, "counter").as_deref(),
            Some("the page of counter has a row in list 'hooks' whose id is missing or not text: Vitruvian Atrium refuses the whole page")
        );
    }

    #[test]
    fn test_kind_of_and_check_params() {
        let req = json::loads(
            r#"{"jsonrpc": "2.0", "id": "a", "method": "notify/hud", "params": {"icon": "hand.wave", "message": "hi"}}"#,
        )
        .unwrap();
        assert_eq!(kind_of(&req).unwrap(), MsgKind::Request);
        assert!(check_params(&req).is_ok());

        let bad_req = json::loads(
            r#"{"jsonrpc": "2.0", "id": "a", "method": "notify/hud", "params": {"icon": "hand.wave", "message": 5}}"#,
        )
        .unwrap();
        assert_eq!(
            check_params(&bad_req).unwrap_err().0,
            "notify/hud with params that are not its own: {'icon': 'hand.wave', 'message': 5}"
        );

        let null_id_err = json::loads(
            r#"{"jsonrpc": "2.0", "id": null, "error": {"code": -32600, "message": "bad"}}"#,
        )
        .unwrap();
        assert_eq!(kind_of(&null_id_err).unwrap(), MsgKind::Failure);

        let missing_id_err =
            json::loads(r#"{"jsonrpc": "2.0", "error": {"code": -32600, "message": "bad"}}"#)
                .unwrap();
        assert!(kind_of(&missing_id_err).is_err());
    }

    #[test]
    fn test_the_hello() {
        struct Kept {
            sent: Vec<Value>,
        }
        impl Transport for Kept {
            fn send(&mut self, message: &Value) -> Result<(), Failure> {
                self.sent.push(message.clone());
                Ok(())
            }
            fn receive(
                &mut self,
                _deadline: Instant,
                _seconds: u64,
                _leaving: bool,
            ) -> Result<Option<Value>, Failure> {
                Ok(Some(
                    json::loads(
                        r#"{"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": "1", "toolVersion": "0"}}"#,
                    )
                    .unwrap(),
                ))
            }
        }

        let manifest = Value::Obj(Vec::new());
        let mut run_modern = Run::new(
            Kept { sent: Vec::new() },
            &manifest,
            "/tmp/data",
            Run::<Kept>::default_features(),
        );
        assert_eq!(run_modern.handshake().unwrap(), "version 1, tool 0");
        let sent_features = run_modern.link.sent[0]
            .get("params")
            .and_then(|p| p.get("features"))
            .and_then(|f| f.as_arr())
            .unwrap();
        let names: Vec<&str> = sent_features.iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(names, FEATURES);

        let mut run_older = Run::new(Kept { sent: Vec::new() }, &manifest, "/tmp/data", None);
        assert_eq!(run_older.handshake().unwrap(), "version 1, tool 0");
        assert!(run_older.link.sent[0]
            .get("params")
            .unwrap()
            .get("features")
            .is_none());
    }

    #[test]
    fn test_a_line_always_waiting() {
        struct AlwaysWaiting {
            give_up: Instant,
        }
        impl Transport for AlwaysWaiting {
            fn send(&mut self, _message: &Value) -> Result<(), Failure> {
                Ok(())
            }
            fn receive(
                &mut self,
                _deadline: Instant,
                _seconds: u64,
                _leaving: bool,
            ) -> Result<Option<Value>, Failure> {
                if Instant::now() >= self.give_up {
                    return Err(Failure::new("read on past its limit"));
                }
                Ok(Some(
                    json::loads(
                        r#"{"jsonrpc": "2.0", "method": "log", "params": {"message": "still here"}}"#,
                    )
                    .unwrap(),
                ))
            }
        }

        let manifest = Value::Obj(Vec::new());
        let mut run = Run::new(
            AlwaysWaiting {
                give_up: Instant::now() + Duration::from_secs(2 * EXIT_SECONDS),
            },
            &manifest,
            "",
            Run::<AlwaysWaiting>::default_features(),
        );
        let started = Instant::now();
        let err = run.last_words().unwrap_err();
        let took = started.elapsed();
        assert_eq!(
            err.0,
            format!("still writing {} seconds after it exited", EXIT_SECONDS)
        );
        assert!(took < Duration::from_secs(EXIT_SECONDS + 1));
    }

    #[test]
    fn test_time_scale_from() {
        assert_eq!(time_scale_from(None), 1);
        assert_eq!(time_scale_from(Some("")), 1);
        assert_eq!(time_scale_from(Some("5")), 5);
        assert_eq!(time_scale_from(Some(" 3 ")), 3);
        assert_eq!(time_scale_from(Some("0")), 1);
        assert_eq!(time_scale_from(Some("-2")), 1);
        assert_eq!(time_scale_from(Some("1.5")), 1);
        assert_eq!(time_scale_from(Some("slow")), 1);
        assert_eq!(time_scale_from(Some("10")), MAX_TIME_SCALE);
        assert_eq!(time_scale_from(Some("11")), 1);
    }

    /// A tool that never answers, behind a stretch of the limits: the wait
    /// is the app's limit times the stretch, never longer, and the failure
    /// says how long it waited.
    #[test]
    fn test_a_stretched_wait_still_ends() {
        struct Silent {
            waits: Vec<(Duration, u64)>,
        }
        impl Transport for Silent {
            fn send(&mut self, _message: &Value) -> Result<(), Failure> {
                Ok(())
            }
            fn receive(
                &mut self,
                deadline: Instant,
                seconds: u64,
                _leaving: bool,
            ) -> Result<Option<Value>, Failure> {
                self.waits
                    .push((deadline.saturating_duration_since(Instant::now()), seconds));
                Err(Failure::new(format!("no answer within {seconds} seconds")))
            }
        }

        let manifest = Value::Obj(Vec::new());
        for (scale, wanted) in [(1, ANSWER_SECONDS), (3, 3 * ANSWER_SECONDS)] {
            let mut run = Run::new(Silent { waits: Vec::new() }, &manifest, "", None);
            run.time_scale = scale;
            let id = Value::Int("1".into());
            let err = run.answer(&id, ANSWER_SECONDS, false).unwrap_err();
            assert_eq!(err.0, format!("no answer within {wanted} seconds"));
            let (left, said) = run.link.waits[0];
            assert_eq!(said, wanted);
            assert!(left <= Duration::from_secs(wanted));
            assert!(left > Duration::from_secs(wanted) - Duration::from_secs(1));

            let err = run.handshake().unwrap_err();
            assert_eq!(
                err.0,
                format!("no answer within {} seconds", scale * FIRST_ANSWER_SECONDS)
            );
        }
    }

    /// A tool that writes forever after it exited, behind a stretch of two:
    /// still caught, after twice the app's limit.
    #[test]
    fn test_a_stretched_exit_still_ends() {
        struct AlwaysWaiting;
        impl Transport for AlwaysWaiting {
            fn send(&mut self, _message: &Value) -> Result<(), Failure> {
                Ok(())
            }
            fn receive(
                &mut self,
                _deadline: Instant,
                _seconds: u64,
                _leaving: bool,
            ) -> Result<Option<Value>, Failure> {
                Ok(Some(
                    json::loads(
                        r#"{"jsonrpc": "2.0", "method": "log", "params": {"message": "still here"}}"#,
                    )
                    .unwrap(),
                ))
            }
        }

        let manifest = Value::Obj(Vec::new());
        let mut run = Run::new(AlwaysWaiting, &manifest, "", None);
        run.time_scale = 2;
        let started = Instant::now();
        let err = run.last_words().unwrap_err();
        let took = started.elapsed();
        assert_eq!(
            err.0,
            format!("still writing {} seconds after it exited", 2 * EXIT_SECONDS)
        );
        assert!(took >= Duration::from_secs(2 * EXIT_SECONDS));
        assert!(took < Duration::from_secs(2 * EXIT_SECONDS + 1));
    }
}
