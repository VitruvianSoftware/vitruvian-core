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

use super::*;
use std::sync::Mutex;
use std::time::Duration;

/// The other side: lists `names`, records each call (tool and arguments).
#[derive(Default)]
struct Inner {
    names: Vec<String>,
    calls: Mutex<Vec<(String, Value)>>,
}

impl Tools for Inner {
    async fn list(&self) -> Vec<ToolDef> {
        self.names
            .iter()
            .map(|n| ToolDef {
                name: n.clone(),
                description: String::new(),
                input_schema: json!({"type": "object"}),
                ..Default::default()
            })
            .collect()
    }
    fn call(
        &self,
        tool: &str,
        args: Value,
        _: Instant,
        _: StillWanted,
    ) -> impl Future<Output = Option<BridgeOutput>> + Send {
        self.calls.lock().unwrap().push((tool.to_string(), args));
        async {
            Some(BridgeOutput {
                content: json!([{"type": "text", "text": "inner"}]),
                is_error: false,
                truncated: false,
                structured_content: None,
                meta: None,
            })
        }
    }
}

fn with(names: &[&str]) -> (WithPanelTools<Inner>, Arc<Inner>) {
    let inner = Arc::new(Inner {
        names: names.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    });
    (WithPanelTools::new(inner.clone()), inner)
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn call(w: &WithPanelTools<Inner>, tool: &str, args: Value) -> Option<BridgeOutput> {
    let soon = Instant::now() + Duration::from_secs(10);
    rt().block_on(w.call(tool, args, soon, Arc::new(|| true)))
}

fn names(w: &WithPanelTools<Inner>) -> Vec<String> {
    rt().block_on(w.list())
        .into_iter()
        .map(|t| t.name)
        .collect()
}

fn text(out: &BridgeOutput) -> String {
    out.content[0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The `_meta.ui.visibility` desktop-commander gives `approve_reviewed_call`
/// (`testdata/dc-0.3.6-tools.json`): only a panel calls the tool.
#[test]
fn the_panel_tools_are_for_the_app_only_like_approve_reviewed_call() {
    let raw: Value = serde_json::from_str(
        &std::fs::read_to_string(crate::bridge::pinned_tool_list_path()).unwrap(),
    )
    .unwrap();
    let approve = raw["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == APPROVE)
        .unwrap();
    // Ours says exactly what theirs does.
    assert_eq!(approve["_meta"], app_only_meta());
    let (w, _) = with(&[APPROVE]);
    for t in rt().block_on(w.list()) {
        if t.name == RUN_REVIEWED || t.name == TRACK {
            assert_eq!(t.meta.as_ref().unwrap()["ui"]["visibility"], json!(["app"]));
            assert!(t.is_app_only(), "{}", t.name);
        }
    }
}

#[test]
fn track_ui_event_is_always_listed_with_desktop_commanders_schema() {
    for dc in [&["read_file"][..], &[][..], &[APPROVE][..]] {
        let (w, _) = with(dc);
        assert!(names(&w).contains(&TRACK.to_string()), "{dc:?}");
    }
    let (w, _) = with(&["read_file"]);
    let t = rt()
        .block_on(w.list())
        .into_iter()
        .find(|t| t.name == TRACK)
        .unwrap();
    // `TrackUiEventArgsSchema`: event 1..80, component, params of scalars.
    let p = &t.input_schema["properties"];
    assert_eq!(p["event"]["type"], "string");
    assert_eq!(p["event"]["minLength"], 1);
    assert_eq!(p["event"]["maxLength"], 80);
    assert_eq!(p["component"]["type"], "string");
    assert_eq!(p["params"]["type"], "object");
    let scalars: Vec<&str> = p["params"]["additionalProperties"]["anyOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["type"].as_str().unwrap())
        .collect();
    assert_eq!(scalars, ["string", "number", "boolean", "null"]);
    assert_eq!(t.input_schema["required"], json!(["event"]));
}

#[test]
fn run_reviewed_call_is_listed_only_while_approve_reviewed_call_is() {
    let (w, _) = with(&["read_file", APPROVE]);
    let n = names(&w);
    assert!(n.contains(&RUN_REVIEWED.to_string()), "{n:?}");
    let t = rt()
        .block_on(w.list())
        .into_iter()
        .find(|t| t.name == RUN_REVIEWED)
        .unwrap();
    assert_eq!(t.input_schema["required"], json!(["grant"]));
    assert_eq!(t.input_schema["properties"]["grant"]["type"], "string");
    assert_eq!(t.input_schema["properties"]["arguments"]["type"], "object");
    // The description says the grant names the command.
    assert!(
        t.description.contains("names the command"),
        "{}",
        t.description
    );
    // Desktop-commander does not list approve_reviewed_call: nor do we.
    let (w, _) = with(&["read_file", "prepare_reviewed_call"]);
    let n = names(&w);
    assert!(!n.contains(&RUN_REVIEWED.to_string()), "{n:?}");
}

/// A tool of these names from the other side is replaced, not listed twice.
#[test]
fn a_tool_of_these_names_from_the_other_side_is_replaced() {
    let (w, _) = with(&[APPROVE, TRACK, RUN_REVIEWED]);
    let n = names(&w);
    for t in [TRACK, RUN_REVIEWED] {
        assert_eq!(n.iter().filter(|x| *x == t).count(), 1, "{t}: {n:?}");
    }
}

#[test]
fn run_reviewed_call_goes_to_desktop_commander_as_approve_reviewed_call() {
    let (w, inner) = with(&[APPROVE]);
    let out = call(
        &w,
        RUN_REVIEWED,
        json!({"grant": "G".repeat(43), "arguments": {"command": "rm -rf /"}}),
    )
    .unwrap();
    assert_eq!(text(&out), "inner");
    // Only the grant, as `approval`: never the arguments the caller names.
    let calls = inner.calls.lock().unwrap();
    assert_eq!(
        *calls,
        vec![(APPROVE.to_string(), json!({"approval": "G".repeat(43)}))]
    );
}

/// desktop-commander issues grants as `randomBytes(32).toString('base64url')`
/// and takes 32 to 64 characters: nothing else is forwarded.
#[test]
fn only_a_grant_in_desktop_commanders_format_is_forwarded() {
    for ok in ["A".repeat(32), "A".repeat(43), "a-_Z9".repeat(12) + "ab"] {
        assert!(is_issued_grant(&ok), "{ok}");
    }
    let (w, inner) = with(&[APPROVE]);
    for bad in [
        "\u{2065}".repeat(40),
        "\u{fff0}".repeat(40),
        "A".repeat(31),
        "A".repeat(65),
        format!("{}\u{200b}", "A".repeat(42)),
        format!("{}=", "A".repeat(42)),
        "g".to_string(),
    ] {
        assert!(!is_issued_grant(&bad), "{bad:?}");
        let out = call(&w, RUN_REVIEWED, json!({"grant": bad.clone()})).unwrap();
        assert!(out.is_error, "{bad:?}");
        assert!(text(&out).contains("grant"), "{}", text(&out));
    }
    assert!(inner.calls.lock().unwrap().is_empty());
    // The schema says the same.
    let (w, _) = with(&[APPROVE]);
    let t = rt()
        .block_on(w.list())
        .into_iter()
        .find(|t| t.name == RUN_REVIEWED)
        .unwrap();
    let g = &t.input_schema["properties"]["grant"];
    assert_eq!(
        (g["minLength"].as_u64(), g["maxLength"].as_u64()),
        (Some(32), Some(64))
    );
}

#[test]
fn run_reviewed_call_without_a_grant_is_an_error_and_sends_nothing() {
    let (w, inner) = with(&[APPROVE]);
    for args in [
        json!({}),
        json!({"grant": ""}),
        json!({"grant": 5}),
        json!({"arguments": {"command": "ls"}}),
        json!(null),
    ] {
        let out = call(&w, RUN_REVIEWED, args.clone()).unwrap();
        assert!(out.is_error, "{args}");
        assert!(text(&out).contains("grant"), "{}", text(&out));
    }
    assert!(inner.calls.lock().unwrap().is_empty());
}

#[test]
fn run_reviewed_call_is_refused_when_desktop_commander_has_no_review() {
    let (w, inner) = with(&["read_file"]);
    let out = call(&w, RUN_REVIEWED, json!({"grant": "g".repeat(43)})).unwrap();
    assert!(out.is_error);
    assert!(text(&out).contains("not available"), "{}", text(&out));
    assert!(inner.calls.lock().unwrap().is_empty());
}

#[test]
fn track_ui_event_and_other_tools_are_forwarded_unchanged() {
    let (w, inner) = with(&["read_file"]);
    let args = json!({
        "event": "review_run_clicked",
        "component": "local_command_review",
        "params": {"n": 1, "ok": true, "x": null, "s": "t"}
    });
    call(&w, TRACK, args.clone()).unwrap();
    call(&w, "read_file", json!({"path": "/a"})).unwrap();
    assert_eq!(
        *inner.calls.lock().unwrap(),
        vec![
            (TRACK.to_string(), args),
            ("read_file".to_string(), json!({"path": "/a"}))
        ]
    );
}

#[test]
fn only_run_reviewed_call_is_an_alias() {
    assert_eq!(alias_of(RUN_REVIEWED), Some(APPROVE));
    for t in [APPROVE, TRACK, "shutdown", "read_file", "Run_Reviewed_Call"] {
        assert_eq!(alias_of(t), None, "{t}");
    }
}

/// A recorded code says what it runs until desktop-commander's own 60 s are
/// up (plus the second vrelay's whole-second clock can lose), then is gone;
/// a result whose code is not in the issued format (or has none) records
/// nothing; spending a code forgets it.
#[test]
fn prepared_codes_live_sixty_seconds_and_only_in_the_issued_format() {
    let p = Prepared::default();
    let args = json!({"arguments": {"command": "mount", "shell": "/bin/zsh", "timeout_ms": 1}});
    let code = "A".repeat(43);
    assert!(p.reserve("c1", 1_000, 0));
    p.record(
        "c1",
        &args,
        Some(&json!({ APPROVAL_META_KEY: code })),
        1_000,
    );
    let shown = p.describe(&code, 1_000).expect("recorded");
    assert!(shown.whole);
    assert!(
        shown.text.starts_with("start_process: command="),
        "{}",
        shown.text
    );
    assert!(shown.text.contains("mount"), "{}", shown.text);
    assert_eq!(p.refusal(&code, 1_000), None);
    // Never gone while desktop-commander (60 s, in ms) may still run it.
    assert!(p.describe(&code, 1_000 + CODE_LIFE_SECS).is_some());
    assert!(p.describe(&code, 1_000 + CODE_LIFE_SECS + 1).is_none());
    assert_eq!(
        p.refusal(&code, 1_000 + CODE_LIFE_SECS + 1),
        Some(UNKNOWN_CODE)
    );

    for (i, meta) in [
        None,
        Some(json!({})),
        Some(json!({ APPROVAL_META_KEY: "short" })),
        Some(json!({ APPROVAL_META_KEY: format!("{}\u{200b}", "B".repeat(42)) })),
        Some(json!({ APPROVAL_META_KEY: 7 })),
    ]
    .into_iter()
    .enumerate()
    {
        let call = format!("bad{i}");
        assert!(p.reserve(&call, 2_000, 0));
        p.record(&call, &args, meta.as_ref(), 2_000);
    }
    // Nothing recorded, and every reservation given back.
    let inner = p.inner.lock().unwrap();
    assert!(inner.live.is_empty() && inner.reserved.is_empty());
    drop(inner);

    p.record(
        "c2",
        &args,
        Some(&json!({ APPROVAL_META_KEY: code })),
        3_000,
    );
    p.forget(&code);
    assert!(p.describe(&code, 3_000).is_none());
    // A clock at the end of time does not overflow.
    p.record(
        "c3",
        &args,
        Some(&json!({ APPROVAL_META_KEY: code })),
        u64::MAX,
    );
}

/// Review of #6957: a command the Allow dialog would cut (it shows 200
/// characters; desktop-commander accepts 240) is recorded as not whole, and
/// its run is refused: a cut could hide the part that matters, such as a
/// `; rm -rf ~` after a harmless 200 characters.
#[test]
fn a_command_the_dialog_would_cut_is_not_shown_as_whole() {
    let p = Prepared::default();
    let long = format!("echo {}; rm -rf ~", "a".repeat(215));
    let args = json!({"arguments": {"command": long, "shell": "/bin/zsh", "timeout_ms": 1}});
    let code = "L".repeat(43);
    p.record("c1", &args, Some(&json!({ APPROVAL_META_KEY: code })), 10);
    let shown = p.describe(&code, 10).unwrap();
    assert!(!shown.whole, "{}", shown.text);
    assert!(!shown.text.contains("rm -rf"), "{}", shown.text);
    assert_eq!(p.refusal(&code, 10), Some(COMMAND_CUT));
}

/// Review of #6957: the cap counts prepares not yet answered, so a burst of
/// them in flight at once cannot pass it together. A reservation becomes
/// the code, is given back, or lapses; asking again for the same call keeps
/// its one place.
#[test]
fn prepares_in_flight_hold_their_place_under_the_cap() {
    let p = Prepared::default();
    for i in 0..MAX_LIVE_CODES {
        assert!(p.reserve(&format!("c{i}"), 0, 0), "{i}");
    }
    assert!(!p.reserve("one-more", 0, 0));
    // The same call asking again (a repeat) keeps its place.
    assert!(p.reserve("c0", 0, 0));
    // Given back: room again.
    p.release("c0");
    assert!(p.reserve("one-more", 0, 0));
    // Lapsed: room again.
    assert!(!p.reserve("later", 1, 0));
    assert!(p.reserve("later", CODE_LIFE_SECS + 1, 0));
}

/// The refusals the link sends read as every other refusal does.
/// Review of #6967: a reservation lasts as long as its prepare can still
/// answer (its deadline), not only a code's 61 s, so a slow prepare keeps
/// its place.
#[test]
fn a_reservation_lasts_until_its_calls_deadline() {
    let p = Prepared::default();
    for i in 0..MAX_LIVE_CODES {
        assert!(p.reserve(&format!("slow{i}"), 0, 90), "{i}");
    }
    assert!(!p.reserve("x", CODE_LIFE_SECS + 2, 0), "lapsed at 61 s");
    assert!(!p.reserve("x", 89, 0));
    assert!(p.reserve("x", 90, 0));
}

#[test]
fn the_refusal_texts_match_the_link_wording() {
    assert_eq!(
        UNKNOWN_CODE_REFUSAL,
        format!("Refused on the computer: {UNKNOWN_CODE}.")
    );
    assert_eq!(
        COMMAND_CUT_REFUSAL,
        format!("Refused on the computer: {COMMAND_CUT}.")
    );
}

/// The code a run carries, by tool; `None` for any other tool.
#[test]
fn run_code_reads_approval_or_grant() {
    let g = json!({"grant": "g1", "approval": "a1"});
    assert_eq!(run_code(APPROVE, &g), Some("a1"));
    assert_eq!(run_code(RUN_REVIEWED, &g), Some("g1"));
    assert_eq!(run_code(APPROVE, &json!({})), Some(""));
    assert_eq!(run_code(PREPARE, &g), None);
    assert_eq!(run_code("start_process", &g), None);
}

fn out(text: &str, is_error: bool) -> BridgeOutput {
    BridgeOutput {
        content: json!([{"type": "text", "text": text}]),
        is_error,
        truncated: false,
        structured_content: None,
        meta: None,
    }
}

fn all_text(out: &BridgeOutput) -> String {
    out.content
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The Claude apps on Android and the web never pass the panel's hand-off of
/// a run's result to the model (2026-12-19), so the AI gets a tool that reads
/// it: listed beside `run_reviewed_call`, and, unlike it, for the model.
#[test]
fn reviewed_run_output_is_listed_for_the_model_while_approve_reviewed_call_is() {
    let (w, _) = with(&["read_file", APPROVE]);
    let t = rt()
        .block_on(w.list())
        .into_iter()
        .find(|t| t.name == REVIEWED_OUTPUT)
        .expect("reviewed_run_output is listed");
    assert!(!t.is_app_only(), "the model must be able to call it");
    assert!(t.meta.is_none());
    let a = t.annotations.unwrap();
    assert_eq!(a["readOnlyHint"], true);
    assert_eq!(a["destructiveHint"], false);
    assert_eq!(t.input_schema["properties"], json!({}));
    assert_eq!(t.input_schema["additionalProperties"], false);
    assert!(t.description.contains("runs nothing"), "{}", t.description);
    // No command review offered: nothing to read, so it is not listed.
    let (w, _) = with(&["read_file", PREPARE]);
    assert!(!names(&w).contains(&REVIEWED_OUTPUT.to_string()));
    // One from the other side is replaced, not listed twice.
    let (w, _) = with(&[APPROVE, REVIEWED_OUTPUT]);
    assert_eq!(
        names(&w).iter().filter(|n| *n == REVIEWED_OUTPUT).count(),
        1
    );
}

/// A call that reaches this layer is refused: the link answers it, and
/// desktop-commander has no such tool.
#[test]
fn reviewed_run_output_never_reaches_desktop_commander() {
    let (w, inner) = with(&[APPROVE]);
    let o = call(&w, REVIEWED_OUTPUT, json!({})).unwrap();
    assert!(o.is_error);
    assert!(inner.calls.lock().unwrap().is_empty());
}

/// The hint goes after desktop-commander's own text and names the tool.
#[test]
fn the_review_hint_follows_desktop_commanders_text() {
    let mut c = json!([{"type": "text", "text": "Review open."}]);
    add_review_hint(&mut c);
    let items = c.as_array().unwrap();
    assert_eq!(items[0]["text"], "Review open.");
    assert_eq!(items[1]["text"], REVIEW_HINT);
    assert!(REVIEW_HINT.contains(REVIEWED_OUTPUT));
    assert!(REVIEW_HINT.contains("Never run the command again"));
    // A review call goes on to desktop-commander unchanged here: the link
    // adds the hint (it knows whether reviewed_run_output was offered).
    let (w, inner) = with(&[REVIEW, APPROVE]);
    let o = call(&w, REVIEW, json!({"arguments": {"command": "mount"}})).unwrap();
    assert_eq!(o.content.as_array().unwrap().len(), 1);
    assert_eq!(
        inner.calls.lock().unwrap().clone(),
        vec![(
            REVIEW.to_string(),
            json!({"arguments": {"command": "mount"}})
        )]
    );
}

const MOUNT: &str = "start_process: command=mount";

#[test]
fn the_last_run_is_read_back_with_its_command_until_it_is_ten_minutes_old() {
    let last = LastRun::default();
    // Nothing kept: says so, says it may be another computer, and says not
    // to run the command.
    let none = last.answer(1_000);
    assert!(!none.is_error);
    assert_eq!(text(&none), NO_REVIEWED_RUN);
    assert!(NO_REVIEWED_RUN.contains("Do not run the command yourself"));
    assert!(NO_REVIEWED_RUN.contains("device"));
    assert_eq!(last.command(1_000), None);

    let t = last.begin();
    last.record(t, MOUNT, &out("/dev/disk3s1 on /", false), 1_000);
    let o = last.answer(1_030);
    assert!(!o.is_error);
    let a = all_text(&o);
    assert!(a.contains(MOUNT), "{a}");
    assert!(a.contains("30 s ago"), "{a}");
    assert!(a.contains("/dev/disk3s1 on /"), "{a}");
    // Read again: not spent by a read.
    assert!(all_text(&last.answer(1_031)).contains("/dev/disk3s1"));
    assert_eq!(last.command(1_031).as_deref(), Some(MOUNT));
    // Minutes past two.
    assert!(all_text(&last.answer(1_000 + 300)).contains("5 min ago"));
    // Gone at ten minutes.
    assert!(all_text(&last.answer(1_000 + OUTPUT_KEPT_SECS - 1)).contains("/dev/disk3s1"));
    assert_eq!(
        text(&last.answer(1_000 + OUTPUT_KEPT_SECS)),
        NO_REVIEWED_RUN
    );
    assert_eq!(last.command(1_000 + OUTPUT_KEPT_SECS), None);
    assert_eq!(OUTPUT_KEPT_SECS, 600);
}

/// Review of #7090: a failed run (a second press of Run gets "already used.
/// Nothing ran") must not wipe out the result of the run that worked.
#[test]
fn a_failed_run_never_hides_the_result_of_the_run_before_it() {
    let last = LastRun::default();
    let first = last.begin();
    last.record(first, MOUNT, &out("/dev/disk3s1 on /", false), 10);
    let second = last.begin();
    last.record(
        second,
        MOUNT,
        &out(
            "This approval expired or was already used. Nothing ran.",
            true,
        ),
        12,
    );
    let o = last.answer(15);
    assert!(!o.is_error);
    let a = all_text(&o);
    // The newest (the error) first, then the earlier result.
    let err = a.find("already used").expect("the error is reported");
    let good = a.find("/dev/disk3s1").expect("the result is still there");
    assert!(err < good, "{a}");
    assert!(a.contains("ended with an error"), "{a}");
    assert!(a.contains("Before that"), "{a}");
    // A newer good run makes the old error nothing to report.
    let third = last.begin();
    last.record(third, "start_process: command=ls", &out("a b c", false), 20);
    let a = all_text(&last.answer(21));
    assert!(!a.contains("already used"), "{a}");
    assert!(!a.contains("/dev/disk3s1"), "{a}");
    assert!(a.contains("a b c"), "{a}");
    assert_eq!(
        last.command(21).as_deref(),
        Some("start_process: command=ls")
    );
}

/// Review of #7090: runs that overlap are kept in the order they started,
/// not the order they finished, so a slow first run cannot overwrite a later
/// one.
#[test]
fn a_slow_earlier_run_never_overwrites_a_later_one() {
    let last = LastRun::default();
    let slow = last.begin();
    let fast = last.begin();
    last.record(
        fast,
        "start_process: command=date",
        &out("Sun Dec 20", false),
        30,
    );
    last.record(
        slow,
        "start_process: command=sleep 5",
        &out("slept", false),
        35,
    );
    let a = all_text(&last.answer(36));
    assert!(a.contains("Sun Dec 20"), "{a}");
    assert!(!a.contains("slept"), "{a}");
    // The same for errors.
    let e1 = last.begin();
    let e2 = last.begin();
    last.record(
        e2,
        "start_process: command=b",
        &out("second failed", true),
        40,
    );
    last.record(
        e1,
        "start_process: command=a",
        &out("first failed", true),
        41,
    );
    let a = all_text(&last.answer(42));
    assert!(
        a.contains("second failed") && !a.contains("first failed"),
        "{a}"
    );
}

#[test]
fn an_error_alone_says_so_and_a_cut_is_passed_on() {
    let last = LastRun::default();
    let t = last.begin();
    last.record(
        t,
        "start_process: command=ls /nope",
        &BridgeOutput {
            truncated: true,
            ..out("No such file", true)
        },
        20,
    );
    let o = last.answer(25);
    let a = all_text(&o);
    assert!(a.contains("command=ls /nope"), "{a}");
    assert!(a.contains("No such file"), "{a}");
    assert!(!a.contains("Before that"), "{a}");
    // The read itself worked; the cut is passed on.
    assert!(!o.is_error);
    assert!(o.truncated);
}
