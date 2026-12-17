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

//! The help centre's tools and pages: first the desk on its own (what it
//! answers, what it logs, what it counts), then through a real relay on a
//! loopback port, on both of its MCP paths, with no computer online.

use std::sync::{Arc, Mutex};

use http::StatusCode;
use serde_json::{json, Value};

use super::*;
use crate::http::tests::{app_harness, harness, Harness, ALICE, BOB, PUBLIC_URL};
use crate::ratelimit::RateLimit;

const ACCEPT: &str = "application/json, text/event-stream";
/// Words a person typed and an AI app wrote: none of them may reach a log.
const QUERY_MARK: &str = "zebra-query-marker";
const NOTE_MARK: &str = "walrus-note-marker";

struct Desk {
    desk: SupportDesk,
    logs: Arc<Mutex<Vec<String>>>,
    metrics: Arc<LinkEnds>,
}

impl Desk {
    fn new() -> Desk {
        let logs = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = logs.clone();
        let log: LogSink = Arc::new(move |l| sink.lock().unwrap().push(l.to_string()));
        let metrics = Arc::new(LinkEnds::default());
        Desk {
            desk: SupportDesk::new("https://relay.example.test/", metrics.clone(), log)
                .with_rate_limit(RateLimit::new(100_000, 100_000)),
            logs,
            metrics,
        }
    }

    fn logged(&self) -> String {
        self.logs.lock().unwrap().join("\n")
    }

    fn call(&self, tool: &str, args: Value, who: &str) -> (String, bool, &'static str) {
        let (result, outcome) = self.desk.call(tool, &args, who);
        let text = result["content"][0]["text"].as_str().unwrap().to_string();
        (text, result["isError"].as_bool().unwrap(), outcome)
    }

    /// Searches and returns the reply and its case id.
    fn search(&self, query: &str, who: &str) -> (String, String) {
        let (text, is_error, _) = self.call(SEARCH_REMOTE_SUPPORT, json!({"query": query}), who);
        assert!(!is_error, "{text}");
        (text.clone(), case_id_in(&text))
    }
}

fn case_id_in(text: &str) -> String {
    let after = text.split("support_case_id: ").nth(1).expect("a case id");
    after.chars().take(32).collect()
}

fn is_case_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

// ------------------------------------------------------------------- search

#[test]
fn a_search_ranks_the_obvious_article_first_and_links_to_it() {
    let d = Desk::new();
    let (text, case) = d.search("my computer is offline", ALICE);
    assert!(is_case_id(&case), "{case}");
    let first = text.find("1. ").expect("a first result");
    let offline = text.find("computer-shows-offline").unwrap();
    assert!(
        offline > first && !text[first..offline].contains("2. "),
        "{text}"
    );
    // The source link is built from the configured address (its slash trimmed).
    assert!(
        text.contains("Source: https://relay.example.test/help/computer-shows-offline"),
        "{text}"
    );
    assert!(
        text.contains("article_id: computer-shows-offline"),
        "{text}"
    );
    assert!(text.contains(REPORT_REMOTE_SUPPORT_OUTCOME), "{text}");
    assert!(text.matches("Source: ").count() <= search::MAX_RESULTS);
}

#[test]
fn every_search_opens_a_fresh_case_even_when_nothing_matches() {
    let d = Desk::new();
    let (a, case_a) = d.search("computer offline", ALICE);
    let (_, case_b) = d.search("computer offline", ALICE);
    assert_ne!(case_a, case_b);
    assert!(a.contains("article_id: "));
    let (none, case_c) = d.search("zzzqqq", ALICE);
    assert!(is_case_id(&case_c), "{none}");
    assert!(
        none.starts_with("No Help Center article matched."),
        "{none}"
    );
    assert!(none.contains("different words"), "{none}");
    assert!(!none.contains("article_id: "), "{none}");
    // And the case can still be reported on.
    let (_, is_error, _) = d.call(
        REPORT_REMOTE_SUPPORT_OUTCOME,
        json!({"support_case_id": case_c, "outcome": "article_not_relevant", "resolution": "none fit"}),
        ALICE,
    );
    assert!(!is_error);
}

#[test]
fn a_search_needs_a_query_and_a_known_kind() {
    let d = Desk::new();
    for args in [
        json!({}),
        json!({"query": ""}),
        json!({"query": "   "}),
        json!({"query": 7}),
    ] {
        let (text, is_error, outcome) = d.call(SEARCH_REMOTE_SUPPORT, args.clone(), ALICE);
        assert!(
            is_error && text.contains("query is required"),
            "{args}: {text}"
        );
        assert_eq!(outcome, "tool_error");
    }
    for kind in [json!("rant"), json!(3)] {
        let (text, is_error, _) = d.call(
            SEARCH_REMOTE_SUPPORT,
            json!({"query": "offline", "kind": kind}),
            ALICE,
        );
        assert!(is_error && text.contains("kind must be"), "{text}");
    }
    for kind in [json!("question"), json!("problem"), Value::Null] {
        let (_, is_error, outcome) = d.call(
            SEARCH_REMOTE_SUPPORT,
            json!({"query": "offline", "kind": kind}),
            ALICE,
        );
        assert!(!is_error);
        assert_eq!(outcome, "ok");
    }
}

#[test]
fn a_search_logs_that_it_happened_but_never_the_words() {
    let d = Desk::new();
    let (_, case) = d.search(&format!("{QUERY_MARK} computer offline"), ALICE);
    let logged = d.logged();
    assert!(!logged.to_lowercase().contains(QUERY_MARK), "{logged}");
    assert!(!logged.contains("my computer"), "{logged}");
    let line: Value = serde_json::from_str(logged.lines().next().unwrap()).unwrap();
    assert_eq!(line["event"], "support_search");
    assert_eq!(line["case_id"], case);
    assert!(line["articles"]
        .as_array()
        .unwrap()
        .contains(&json!("computer-shows-offline")));
    assert_eq!(line["hits"], line["articles"].as_array().unwrap().len());
}

// --------------------------------------------------------------------- read

#[test]
fn reading_an_article_gives_all_of_it_and_its_source_link() {
    let d = Desk::new();
    let (text, is_error, outcome) = d.call(
        READ_REMOTE_SUPPORT_ARTICLE,
        json!({"article_id": "computer-shows-offline"}),
        ALICE,
    );
    let a = articles::find("computer-shows-offline").unwrap();
    assert!(!is_error, "{text}");
    assert_eq!(outcome, "ok");
    assert!(text.starts_with(&a.title), "{text}");
    assert!(text.contains("Source: https://relay.example.test/help/computer-shows-offline"));
    assert!(text.contains(&a.body), "the whole article");
    let line: Value = serde_json::from_str(d.logged().lines().next().unwrap()).unwrap();
    assert_eq!(line["event"], "support_read");
    assert_eq!(line["article_id"], "computer-shows-offline");
}

#[test]
fn an_unknown_article_is_a_plain_error_naming_the_search_tool_and_is_not_echoed() {
    let d = Desk::new();
    let (text, is_error, outcome) = d.call(
        READ_REMOTE_SUPPORT_ARTICLE,
        json!({"article_id": QUERY_MARK}),
        ALICE,
    );
    assert!(is_error, "{text}");
    assert_eq!(outcome, "tool_error");
    assert!(text.contains(SEARCH_REMOTE_SUPPORT), "{text}");
    assert!(!text.contains(QUERY_MARK) && !d.logged().contains(QUERY_MARK));
    let (text, is_error, _) = d.call(READ_REMOTE_SUPPORT_ARTICLE, json!({}), ALICE);
    assert!(
        is_error && text.contains("article_id is required"),
        "{text}"
    );
}

// ------------------------------------------------------------------- report

fn report(case: &str, outcome: &str, note: &str) -> Value {
    json!({"support_case_id": case, "outcome": outcome, "resolution": note})
}

#[test]
fn an_outcome_is_recorded_with_its_articles_and_counted_but_the_note_is_not_kept() {
    let d = Desk::new();
    let (_, case) = d.search("computer offline", ALICE);
    let (text, is_error, outcome) = d.call(
        REPORT_REMOTE_SUPPORT_OUTCOME,
        report(&case, "resolved", &format!("it was {NOTE_MARK}")),
        ALICE,
    );
    assert!(!is_error, "{text}");
    assert_eq!(outcome, "ok");
    assert!(text.contains("note was not stored"), "{text}");
    assert!(!text.contains(NOTE_MARK), "the note is not echoed: {text}");
    let logged = d.logged();
    assert!(!logged.contains(NOTE_MARK), "{logged}");
    let line: Value = serde_json::from_str(logged.lines().last().unwrap()).unwrap();
    assert_eq!(line["event"], "support_outcome");
    assert_eq!(line["case_id"], case);
    assert_eq!(line["outcome"], "resolved");
    assert_eq!(line["case_known"], true);
    assert!(line["articles"]
        .as_array()
        .unwrap()
        .contains(&json!("computer-shows-offline")));
    assert_eq!(d.metrics.support_outcome("resolved"), 1);
    assert!(d
        .metrics
        .render()
        .contains("relay_support_outcomes_total{outcome=\"resolved\"} 1\n"));
    assert!(!d.metrics.render().contains(NOTE_MARK));
}

#[test]
fn the_same_case_can_be_reported_again_when_the_outcome_changes() {
    let d = Desk::new();
    let (_, case) = d.search("computer offline", ALICE);
    for (outcome, want) in [("still_blocked", true), ("resolved", true)] {
        let (text, is_error, _) = d.call(
            REPORT_REMOTE_SUPPORT_OUTCOME,
            report(&case, outcome, "n"),
            ALICE,
        );
        assert_eq!(!is_error, want, "{text}");
    }
    assert_eq!(d.metrics.support_outcome("still_blocked"), 1);
    assert_eq!(d.metrics.support_outcome("resolved"), 1);
    let lines: Vec<Value> = d
        .logged()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .filter(|l: &Value| l["event"] == "support_outcome")
        .collect();
    assert_eq!(lines.len(), 2);
    assert!(lines
        .iter()
        .all(|l| l["case_id"] == case && l["case_known"] == true));
}

#[test]
fn the_outcome_must_be_one_of_the_four_and_the_rest_must_be_well_formed() {
    let d = Desk::new();
    let (_, case) = d.search("computer offline", ALICE);
    for outcome in [
        "resolved",
        "still_blocked",
        "article_not_relevant",
        "gave_up",
    ] {
        let (text, is_error, _) = d.call(
            REPORT_REMOTE_SUPPORT_OUTCOME,
            report(&case, outcome, "n"),
            ALICE,
        );
        assert!(!is_error, "{outcome}: {text}");
    }
    let before = d.logged();
    for (args, fragment) in [
        (report(&case, "fixed", "n"), "outcome must be one of"),
        (report(&case, "RESOLVED", "n"), "outcome must be one of"),
        (
            json!({"support_case_id": case, "resolution": "n"}),
            "outcome must be one of",
        ),
        (
            report("not-a-case", "resolved", "n"),
            "support_case_id must be",
        ),
        (
            report(&format!("{case}00"), "resolved", "n"),
            "support_case_id must be",
        ),
        (
            report(&"g".repeat(32), "resolved", "n"),
            "support_case_id must be",
        ),
        (
            json!({"outcome": "resolved", "resolution": "n"}),
            "support_case_id must be",
        ),
        (
            json!({"support_case_id": case, "outcome": "resolved"}),
            "resolution is required",
        ),
        (report(&case, "resolved", "   "), "resolution is required"),
        (
            report(&case, "resolved", &"x".repeat(RESOLUTION_MAX_CHARS + 1)),
            "too long",
        ),
    ] {
        let (text, is_error, outcome) = d.call(REPORT_REMOTE_SUPPORT_OUTCOME, args.clone(), ALICE);
        assert!(is_error && text.contains(fragment), "{args}: {text}");
        assert_eq!(outcome, "tool_error");
    }
    // None of the refusals logged or counted anything.
    assert_eq!(d.logged(), before);
    assert_eq!(
        SUPPORT_OUTCOMES
            .iter()
            .map(|o| d.metrics.support_outcome(o))
            .sum::<u64>(),
        4
    );
    // The cap is on characters, not bytes.
    let (text, is_error, _) = d.call(
        REPORT_REMOTE_SUPPORT_OUTCOME,
        report(&case, "gave_up", &"é".repeat(RESOLUTION_MAX_CHARS)),
        ALICE,
    );
    assert!(!is_error, "{text}");
}

#[test]
fn a_case_that_is_not_the_callers_is_recorded_without_its_articles() {
    let d = Desk::new();
    let (_, alices) = d.search("computer offline", ALICE);
    // Bob names Alice's case, and one that was never handed out.
    for case in [
        alices.clone(),
        "0123456789abcdef0123456789abcdef".to_string(),
    ] {
        let (text, is_error, _) = d.call(
            REPORT_REMOTE_SUPPORT_OUTCOME,
            report(&case, "gave_up", "n"),
            BOB,
        );
        assert!(!is_error, "{text}");
    }
    let lines: Vec<Value> = d
        .logged()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .filter(|l: &Value| l["event"] == "support_outcome")
        .collect();
    assert_eq!(lines.len(), 2);
    for l in &lines {
        assert_eq!(l["case_known"], false, "{l}");
        assert_eq!(l["articles"], json!([]), "{l}");
    }
    // An upper-case id is the same id.
    let (_, is_error, _) = d.call(
        REPORT_REMOTE_SUPPORT_OUTCOME,
        report(&alices.to_uppercase(), "resolved", "n"),
        ALICE,
    );
    assert!(!is_error);
    assert!(d
        .logged()
        .lines()
        .last()
        .unwrap()
        .contains("\"case_known\":true"));
}

#[test]
fn a_person_keeps_only_their_latest_cases() {
    let d = Desk::new();
    let (_, first) = d.search("computer offline", ALICE);
    for _ in 0..MAX_CASES_PER_PERSON {
        d.search("computer offline", ALICE);
    }
    assert!(
        d.desk.articles_of(ALICE, &first).is_none(),
        "the oldest was let go"
    );
    assert_eq!(
        d.desk.cases.lock().unwrap()[ALICE].len(),
        MAX_CASES_PER_PERSON
    );
}

// -------------------------------------------------------------- rate limits

#[test]
fn the_help_tools_have_a_bucket_per_person() {
    let mut d = Desk::new();
    d.desk = SupportDesk::new("https://relay.example.test", d.metrics.clone(), {
        let sink = d.logs.clone();
        Arc::new(move |l| sink.lock().unwrap().push(l.to_string()))
    })
    .with_rate_limit(RateLimit::new(1, 2));
    for _ in 0..2 {
        assert!(
            !d.call(SEARCH_REMOTE_SUPPORT, json!({"query": "offline"}), ALICE)
                .1
        );
    }
    let (text, is_error, outcome) =
        d.call(SEARCH_REMOTE_SUPPORT, json!({"query": "offline"}), ALICE);
    assert!(is_error && outcome == RATE_LIMITED_OUTCOME, "{text}");
    assert_eq!(text, RATE_LIMITED_MESSAGE);
    // Bob has his own, and a refused call opened no case and logged nothing.
    assert!(
        !d.call(
            READ_REMOTE_SUPPORT_ARTICLE,
            json!({"article_id": "update-vrelay"}),
            BOB
        )
        .1
    );
    assert_eq!(d.logged().matches("support_search").count(), 2);
}

// ---------------------------------------------------------- the tool listing

#[test]
fn the_tool_definitions_say_what_is_required_and_what_is_recorded() {
    let defs = tool_defs();
    let names: Vec<&str> = defs.iter().map(|d| d["name"].as_str().unwrap()).collect();
    assert_eq!(names, TOOL_NAMES);
    let required = |d: &Value| -> Vec<String> {
        serde_json::from_value(d["inputSchema"]["required"].clone()).unwrap()
    };
    assert_eq!(required(&defs[0]), ["query"]);
    assert_eq!(required(&defs[1]), ["article_id"]);
    assert_eq!(
        required(&defs[2]),
        ["support_case_id", "outcome", "resolution"]
    );
    assert_eq!(
        defs[0]["inputSchema"]["properties"]["kind"]["enum"],
        json!(["question", "problem"])
    );
    assert_eq!(
        defs[2]["inputSchema"]["properties"]["outcome"]["enum"],
        json!([
            "resolved",
            "still_blocked",
            "article_not_relevant",
            "gave_up"
        ])
    );
    assert!(defs[0]["description"]
        .as_str()
        .unwrap()
        .contains("does not record your search words"));
    assert!(defs[2]["description"]
        .as_str()
        .unwrap()
        .contains("not stored or logged"));
    for d in &defs {
        assert!(d["inputSchema"]["properties"].get("device").is_none());
        assert!(is_support_tool(d["name"].as_str().unwrap()));
    }
    assert!(!is_support_tool("relay_help"));
}

// ------------------------------------------------- through a real relay

async fn rpc_on(h: &Harness, path: &str, sub: &str, session: Option<&str>, body: Value) -> Value {
    let r = h
        .send(
            "POST",
            path,
            &h.mcp_headers(sub, session),
            &body.to_string(),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.json()
}

/// A session on `path` (Claude's `/mcp/d/..` or Gemini's `/mcp/app/..`).
async fn open(h: &Harness, path: &str, sub: &str) -> String {
    let headers = h.mcp_headers(sub, None);
    let r = h
        .send(
            "POST",
            path,
            &headers,
            &json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
                    "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                               "clientInfo": {"name": "test", "version": "0"}}})
            .to_string(),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.header("mcp-session-id").expect("a session id")
}

async fn call_on(
    h: &Harness,
    path: &str,
    session: &str,
    tool: &str,
    args: Value,
) -> (String, bool) {
    let r = rpc_on(
        h,
        path,
        ALICE,
        Some(session),
        json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
               "params": {"name": tool, "arguments": args}}),
    )
    .await;
    let result = &r["result"];
    (
        result["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{r}"))
            .to_string(),
        result["isError"].as_bool().unwrap(),
    )
}

#[tokio::test]
async fn both_mcp_paths_list_the_three_tools_with_no_computer_online() {
    for for_apps in [false, true] {
        let h = if for_apps {
            app_harness().await
        } else {
            harness().await
        };
        let (device, _) = h.new_device(ALICE).await;
        let path = format!("/mcp/{}/{device}", if for_apps { "app" } else { "d" });
        let session = open(&h, &path, ALICE).await;
        let r = rpc_on(
            &h,
            &path,
            ALICE,
            Some(&session),
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        )
        .await;
        let tools = r["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        for want in TOOL_NAMES {
            assert!(names.contains(&want), "{path}: {names:?}");
        }
        // They sit with the relay's other own tools, after them.
        let at = |n: &str| names.iter().position(|x| *x == n).unwrap();
        assert!(at("relay_help") < at(SEARCH_REMOTE_SUPPORT), "{names:?}");
        assert_eq!(
            at(READ_REMOTE_SUPPORT_ARTICLE),
            at(SEARCH_REMOTE_SUPPORT) + 1
        );
        assert_eq!(
            at(REPORT_REMOTE_SUPPORT_OUTCOME),
            at(SEARCH_REMOTE_SUPPORT) + 2
        );
        let search = &tools[at(SEARCH_REMOTE_SUPPORT)];
        assert!(
            search["inputSchema"]["properties"].get("device").is_none(),
            "no `device` is added"
        );
    }
}

#[tokio::test]
async fn the_tools_answer_from_the_relay_on_both_paths_while_every_computer_is_offline() {
    for for_apps in [false, true] {
        let h = if for_apps {
            app_harness().await
        } else {
            harness().await
        };
        let (device, _) = h.new_device(ALICE).await;
        let path = format!("/mcp/{}/{device}", if for_apps { "app" } else { "d" });
        let session = open(&h, &path, ALICE).await;

        let (text, is_error) = call_on(
            &h,
            &path,
            &session,
            SEARCH_REMOTE_SUPPORT,
            json!({"query": format!("{QUERY_MARK} computer offline"), "kind": "problem"}),
        )
        .await;
        assert!(!is_error, "{path}: {text}");
        assert!(
            text.contains(&format!("Source: {PUBLIC_URL}/help/computer-shows-offline")),
            "the link uses the relay's configured address: {text}"
        );
        let case = case_id_in(&text);
        assert!(is_case_id(&case), "{text}");

        let (text, is_error) = call_on(
            &h,
            &path,
            &session,
            READ_REMOTE_SUPPORT_ARTICLE,
            json!({"article_id": "computer-shows-offline"}),
        )
        .await;
        assert!(!is_error && text.contains("vrelay status"), "{text}");

        let (text, is_error) = call_on(
            &h,
            &path,
            &session,
            REPORT_REMOTE_SUPPORT_OUTCOME,
            report(&case, "resolved", NOTE_MARK),
        )
        .await;
        assert!(!is_error, "{text}");
        assert_eq!(h.app.link_ends.support_outcome("resolved"), 1);

        // What the relay logged: the case, the articles and the outcome; never the words.
        let logs = h.logs();
        assert!(!logs.to_lowercase().contains(QUERY_MARK), "{path}: {logs}");
        assert!(!logs.contains(NOTE_MARK), "{path}: {logs}");
        assert!(logs.contains(&format!("\"case_id\":\"{case}\"")), "{logs}");
        assert!(logs.contains("\"event\":\"support_outcome\""), "{logs}");
        assert!(logs.contains("\"event\":\"support_read\""), "{logs}");
        // The per-call line says which tool and how big, nothing else.
        assert!(
            logs.contains(&format!("\"tool\":\"{SEARCH_REMOTE_SUPPORT}\"")),
            "{logs}"
        );
    }
}

#[tokio::test]
async fn the_help_tools_need_a_signed_in_caller() {
    let h = harness().await;
    let (device, _) = h.new_device(ALICE).await;
    let r = h
        .send(
            "POST",
            &format!("/mcp/d/{device}"),
            &[
                ("accept", ACCEPT.to_string()),
                ("content-type", "application/json".to_string()),
            ],
            &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                    "params": {"name": SEARCH_REMOTE_SUPPORT, "arguments": {"query": "x"}}})
            .to_string(),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{}", r.body);
    assert!(!h.logs().contains("support_search"));
}

// ------------------------------------------------------------ the web pages

#[tokio::test]
async fn help_pages_are_public_html_with_the_dashboards_security_headers() {
    let h = harness().await;
    let index = h.get("/help").await;
    assert_eq!(index.status, StatusCode::OK, "{}", index.body);
    assert_eq!(
        index.header("content-type").as_deref(),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(
        index.header("content-security-policy").as_deref(),
        Some("default-src 'self'; frame-ancestors 'none'; form-action 'self'")
    );
    assert_eq!(
        index.header("x-content-type-options").as_deref(),
        Some("nosniff")
    );
    assert_eq!(
        index.header("cache-control").as_deref(),
        Some("public, max-age=300")
    );
    assert!(index.headers.get("set-cookie").is_none());
    assert!(index
        .body
        .contains("<link rel=\"stylesheet\" href=\"/static/relay.css\">"));
    for a in articles::all() {
        assert!(
            index.body.contains(&format!("href=\"/help/{}\"", a.id)),
            "{}",
            a.id
        );
        assert!(
            index.body.contains(&crate::dashboard::pages::esc(&a.title)),
            "{}",
            a.id
        );
        assert!(
            index
                .body
                .contains(&crate::dashboard::pages::esc(&a.summary)),
            "{}",
            a.id
        );
    }
    // Each article is its own page, rendered, with the way back.
    for a in articles::all() {
        let page = h.get(&format!("/help/{}", a.id)).await;
        assert_eq!(page.status, StatusCode::OK, "{}", a.id);
        assert_eq!(
            page.header("content-type").as_deref(),
            Some("text/html; charset=utf-8")
        );
        assert!(page.body.contains("<article class=\"help\">"), "{}", a.id);
        assert!(
            page.body.contains(&crate::dashboard::pages::esc(&a.title)),
            "{}",
            a.id
        );
        assert!(page.body.contains("href=\"/help\""), "{}", a.id);
        assert!(
            !page.body.contains("```") && !page.body.contains("**"),
            "{}",
            a.id
        );
    }
    let rules = h
        .get("/help/rules-toml-hide-tools-and-ask-less-often")
        .await;
    assert!(rules.body.contains("<table>") && rules.body.contains("<code>vrelay reload</code>"));
}

#[tokio::test]
async fn an_unknown_help_page_is_a_404_and_other_methods_do_not_reach_it() {
    let h = harness().await;
    for path in ["/help/nope", "/help/..%2Fetc", "/help/A_B", "/help/a/b"] {
        let r = h.get(path).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{path}");
        assert!(
            r.body.contains("We could not find that help article"),
            "{}",
            r.body
        );
        assert!(r.body.contains("href=\"/help\""), "{}", r.body);
    }
    // The help pages answer GET; nothing else is routed to them.
    let r = h.send("POST", "/help", &[], "").await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(r.body, "not found");
}

// ------------------------------------------------ the limits article

/// The limits article quotes numbers that live in code. Each one is built from
/// its constant here, so changing a limit without the article (or the other
/// way round) fails this test.
#[test]
fn the_limits_article_quotes_the_limits_the_code_enforces() {
    use crate::ratelimit::{
        CALLS_PER_MINUTE_PER_USER, CHECKS_PER_MINUTE_PER_USER, CHECK_BURST, OWN_TOOLS_BURST,
        OWN_TOOLS_PER_MINUTE_PER_USER, RATE_BURST,
    };
    use crate::store::MAX_DEVICES_PER_USER;
    use vitruvian_relay_protocol::CALL_BUDGET_SECS;
    let body = &articles::find("limits-and-rate-limits").unwrap().body;
    for sentence in [
        format!("make about {CALLS_PER_MINUTE_PER_USER} tool calls a minute, with a burst of {RATE_BURST}"),
        format!("`check_request` has its own allowance: {CHECKS_PER_MINUTE_PER_USER} a minute, with a burst of {CHECK_BURST}."),
        format!("`list_devices` and `relay_help` share an allowance: {OWN_TOOLS_PER_MINUTE_PER_USER} a minute, with a burst of {OWN_TOOLS_BURST}."),
        format!("share an allowance of their own: {PER_MINUTE} a minute, with a burst of {BURST}."),
        format!("A call has {CALL_BUDGET_SECS} seconds to finish."),
        format!("up to {MAX_DEVICES_PER_USER} computers"),
    ] {
        assert!(body.contains(&sentence), "the article lacks: {sentence}");
    }
    // The help tools are not in the shared `list_devices` bucket.
    assert!(!body.contains("`relay_help` and the help tools"));
}

/// HEAD asks for what GET would say, without the body: the same status and
/// headers (and the length GET would send), and nothing for the dashboard
/// router to answer instead.
#[tokio::test]
async fn head_on_a_help_page_answers_like_get_without_a_body() {
    let h = harness().await;
    for path in ["/help", "/help/computer-shows-offline", "/help/nope"] {
        let get = h.get(path).await;
        let head = h.send("HEAD", path, &[], "").await;
        assert_eq!(head.status, get.status, "{path}");
        assert!(head.body.is_empty(), "{path}: {}", head.body);
        for name in [
            "content-type",
            "cache-control",
            "content-security-policy",
            "x-content-type-options",
            "referrer-policy",
        ] {
            assert_eq!(head.header(name), get.header(name), "{path} {name}");
        }
        assert_eq!(
            head.header("content-length"),
            Some(get.body.len().to_string()),
            "{path}"
        );
    }
    assert_eq!(
        h.send("HEAD", "/help", &[], "").await.status,
        StatusCode::OK
    );
    assert_eq!(
        h.send("HEAD", "/help/nope", &[], "").await.status,
        StatusCode::NOT_FOUND
    );
}
