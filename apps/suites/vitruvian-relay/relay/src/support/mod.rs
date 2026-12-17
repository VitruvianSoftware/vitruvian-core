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

//! The help centre: help articles about Vitruvian Desktop Relay, shown as
//! public pages (`/help`, [`pages`]) and answered to AI apps by three of the
//! relay's own tools. The tools never reach a computer, so they work while
//! every computer is offline.
//!
//! | Tool | What it does |
//! |---|---|
//! | `search_remote_support` | Ranks the articles for a few words and hands out a fresh `support_case_id` |
//! | `read_remote_support_article` | One whole article, with its source link |
//! | `report_remote_support_outcome` | Records how a case ended (`resolved`, `still_blocked`, `article_not_relevant`, `gave_up`) |
//!
//! **What is recorded, and what is not.** The search words and the outcome's
//! note are what a person or an AI app wrote, and the relay keeps nothing of
//! that kind: neither is written to the log, the database or a metric. A
//! search logs only that it happened, the ids of the articles it returned and
//! its case id; a read logs the article's id; an outcome logs the case id, the
//! outcome (one of four fixed words) and the articles that case returned, and
//! counts the outcome in `relay_support_outcomes_total`. The articles a case
//! returned are kept in memory for a day so the outcome can name them.

pub mod articles;
pub mod markdown;
pub mod pages;
pub mod search;

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::metrics::{LinkEnds, SUPPORT_OUTCOMES};
use crate::ratelimit::{RateLimit, RATE_LIMITED_MESSAGE, RATE_LIMITED_OUTCOME};
use crate::{log_event, random_id, LogSink};

use self::search::Kind;

pub const SEARCH_REMOTE_SUPPORT: &str = "search_remote_support";
pub const READ_REMOTE_SUPPORT_ARTICLE: &str = "read_remote_support_article";
pub const REPORT_REMOTE_SUPPORT_OUTCOME: &str = "report_remote_support_outcome";

/// The three tools' names, in the order they are listed.
pub const TOOL_NAMES: [&str; 3] = [
    SEARCH_REMOTE_SUPPORT,
    READ_REMOTE_SUPPORT_ARTICLE,
    REPORT_REMOTE_SUPPORT_OUTCOME,
];

/// True for the three help tools.
pub fn is_support_tool(name: &str) -> bool {
    TOOL_NAMES.contains(&name)
}

/// Where the source links point when the relay is not told its own address
/// (tests; the server always is).
pub const DEFAULT_PUBLIC_URL: &str = "https://relay.vitruviansoftware.dev";

/// Searches and reads per person: a bucket of their own, so looking for help
/// never uses up the calls, or `list_devices`.
const PER_MINUTE: u32 = 30;
const BURST: u32 = 10;

/// The longest outcome note taken (it is never stored; the cap keeps a reply
/// to one short note).
pub const RESOLUTION_MAX_CHARS: usize = 500;
/// How long, and how many of, a person's cases the relay remembers the
/// articles of.
const CASE_KEEP: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_CASES_PER_PERSON: usize = 20;
/// Most people with cases remembered at once; past it, new people's cases are
/// simply not remembered (an outcome is still recorded, without the articles).
const MAX_PEOPLE: usize = 5_000;

const QUERY_HELP: &str =
    "query is required: a few words describing one problem, such as \"computer offline\".";
const KIND_HELP: &str = "kind must be \"question\" or \"problem\", or left out.";
const CASE_HELP: &str =
    "support_case_id must be the id that search_remote_support returned. Search first, then report.";
const RESOLUTION_HELP: &str =
    "resolution is required: a short note on how it ended, in a sentence or two.";

struct Case {
    id: String,
    articles: Vec<&'static str>,
    at: Instant,
}

/// The help centre's state: the per-person limit, the cases handed out, and
/// where outcomes are counted.
pub struct SupportDesk {
    /// The relay's own address, for the articles' source links.
    public_url: String,
    metrics: Arc<LinkEnds>,
    log: LogSink,
    limiter: RateLimit,
    cases: Mutex<HashMap<String, VecDeque<Case>>>,
}

impl SupportDesk {
    pub fn new(public_url: &str, metrics: Arc<LinkEnds>, log: LogSink) -> SupportDesk {
        SupportDesk {
            public_url: public_url.trim_end_matches('/').to_string(),
            metrics,
            log,
            limiter: RateLimit::new(PER_MINUTE, BURST),
            cases: Mutex::new(HashMap::new()),
        }
    }

    /// Replaces the per-person limit (tests).
    pub fn with_rate_limit(mut self, limiter: RateLimit) -> Self {
        self.limiter = limiter;
        self
    }

    /// An article's address on this relay.
    pub fn source_link(&self, id: &str) -> String {
        format!("{}/help/{id}", self.public_url)
    }

    /// Answers one of the three tools for the person `subject`: the result
    /// and the outcome word for the call log (`ok`, `tool_error` or
    /// `rate_limited`).
    pub fn call(&self, tool: &str, args: &Value, subject: &str) -> (Value, &'static str) {
        if self.limiter.check(subject).is_err() {
            return (reply(RATE_LIMITED_MESSAGE, true), RATE_LIMITED_OUTCOME);
        }
        let (text, is_error) = match tool {
            SEARCH_REMOTE_SUPPORT => self.search(args, subject),
            READ_REMOTE_SUPPORT_ARTICLE => self.read(args),
            REPORT_REMOTE_SUPPORT_OUTCOME => self.report(args, subject),
            _ => ("Unknown help tool.".to_string(), true),
        };
        (
            reply(&text, is_error),
            if is_error { "tool_error" } else { "ok" },
        )
    }

    fn search(&self, args: &Value, subject: &str) -> (String, bool) {
        let Some(query) = args
            .get("query")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|q| !q.is_empty())
        else {
            return (QUERY_HELP.into(), true);
        };
        let kind = match args.get("kind") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => match Kind::parse(s) {
                Some(k) => Some(k),
                None => return (KIND_HELP.into(), true),
            },
            Some(_) => return (KIND_HELP.into(), true),
        };
        let hits = search::search(query, kind);
        let case_id = random_id();
        let ids: Vec<&'static str> = hits.iter().map(|h| h.article.id.as_str()).collect();
        self.remember(subject, &case_id, &ids);
        // The words searched for are never logged: only that a search
        // happened, what it returned, and which case it opened.
        log_event(
            &self.log,
            "support_search",
            json!({"case_id": case_id, "articles": ids, "hits": ids.len()}),
        );
        let next = format!(
            "After the person has tried the steps and the result is known, call \
             {REPORT_REMOTE_SUPPORT_OUTCOME} with support_case_id \"{case_id}\"."
        );
        if hits.is_empty() {
            return (
                format!(
                    "No Help Center article matched. Try again with a few different words about \
                     one problem (for example \"computer offline\", \"add to Gemini\" or \
                     \"approval dialog\"), or tell the person this is not covered. \
                     support_case_id: {case_id}\n\n\
                     If none of the articles answers the problem, call \
                     {REPORT_REMOTE_SUPPORT_OUTCOME} with support_case_id \"{case_id}\" and \
                     outcome still_blocked or article_not_relevant."
                ),
                false,
            );
        }
        let mut out =
            format!("Help Center articles for this problem. support_case_id: {case_id}\n");
        for (n, hit) in hits.iter().enumerate() {
            let a = hit.article;
            out.push_str(&format!(
                "\n{}. {}\n   article_id: {}\n   {}\n   Source: {}\n",
                n + 1,
                a.title,
                a.id,
                a.summary,
                self.source_link(&a.id)
            ));
        }
        out.push_str(&format!(
            "\nFor the full steps, call {READ_REMOTE_SUPPORT_ARTICLE} with an article_id. \
             Share the article's source link with the person.\n{next}"
        ));
        (out, false)
    }

    fn read(&self, args: &Value) -> (String, bool) {
        let Some(id) = args
            .get("article_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|i| !i.is_empty())
        else {
            return (
                format!("article_id is required: an id from {SEARCH_REMOTE_SUPPORT}."),
                true,
            );
        };
        let Some(article) = articles::find(id) else {
            // What was asked for is not echoed or logged: it is not ours.
            log_event(&self.log, "support_read", json!({"found": false}));
            return (
                format!(
                    "There is no Help Center article with that id. Call {SEARCH_REMOTE_SUPPORT} \
                     to find the right article_id."
                ),
                true,
            );
        };
        log_event(
            &self.log,
            "support_read",
            json!({"found": true, "article_id": article.id}),
        );
        (
            format!(
                "{}\nSource: {}\n\n{}\n",
                article.title,
                self.source_link(&article.id),
                article.body
            ),
            false,
        )
    }

    fn report(&self, args: &Value, subject: &str) -> (String, bool) {
        let case_id = args
            .get("support_case_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|c| c.len() == 32 && c.bytes().all(|b| b.is_ascii_hexdigit()));
        let Some(case_id) = case_id else {
            return (CASE_HELP.into(), true);
        };
        let outcome = args
            .get("outcome")
            .and_then(Value::as_str)
            .and_then(|o| SUPPORT_OUTCOMES.iter().find(|known| **known == o));
        let Some(outcome) = outcome else {
            return (
                format!("outcome must be one of: {}.", SUPPORT_OUTCOMES.join(", ")),
                true,
            );
        };
        let note = args
            .get("resolution")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|r| !r.is_empty());
        let Some(note) = note else {
            return (RESOLUTION_HELP.into(), true);
        };
        if note.chars().count() > RESOLUTION_MAX_CHARS {
            return (
                format!("resolution is too long: keep it to {RESOLUTION_MAX_CHARS} characters."),
                true,
            );
        }
        let case_id = case_id.to_ascii_lowercase();
        let articles = self.articles_of(subject, &case_id);
        // The note is read for its length and then dropped: it goes nowhere.
        log_event(
            &self.log,
            "support_outcome",
            json!({"case_id": case_id, "outcome": outcome,
                   "case_known": articles.is_some(),
                   "articles": articles.unwrap_or_default()}),
        );
        self.metrics.record_support_outcome(outcome);
        (
            format!(
                "Recorded outcome \"{outcome}\" for support case {case_id}. Only the outcome and \
                 the help articles involved were kept: your note was not stored, and nothing in \
                 the person's account, devices or files was changed. If the outcome changes later, \
                 call {REPORT_REMOTE_SUPPORT_OUTCOME} again with the same support_case_id."
            ),
            false,
        )
    }

    /// Remembers which articles a search returned, for its outcome. Cases are
    /// kept per person, newest last, a day and a few at a time.
    fn remember(&self, subject: &str, case_id: &str, ids: &[&'static str]) {
        let now = Instant::now();
        let mut cases = self.cases.lock().unwrap();
        if !cases.contains_key(subject) && cases.len() >= MAX_PEOPLE {
            cases.retain(|_, list| list.back().is_some_and(|c| now - c.at < CASE_KEEP));
            if cases.len() >= MAX_PEOPLE {
                return;
            }
        }
        let list = cases.entry(subject.to_string()).or_default();
        while list.front().is_some_and(|c| now - c.at >= CASE_KEEP) {
            list.pop_front();
        }
        list.push_back(Case {
            id: case_id.to_string(),
            articles: ids.to_vec(),
            at: now,
        });
        while list.len() > MAX_CASES_PER_PERSON {
            list.pop_front();
        }
    }

    /// The articles a case of this person returned, or `None` if it is not
    /// one the relay remembers for them (someone else's, expired, or from
    /// before a restart).
    fn articles_of(&self, subject: &str, case_id: &str) -> Option<Vec<&'static str>> {
        let now = Instant::now();
        self.cases
            .lock()
            .unwrap()
            .get(subject)?
            .iter()
            .find(|c| c.id == case_id && now - c.at < CASE_KEEP)
            .map(|c| c.articles.clone())
    }
}

fn reply(text: &str, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": is_error})
}

/// The three tools as `tools/list` shows them.
pub fn tool_defs() -> Vec<Value> {
    vec![
        json!({
            "name": SEARCH_REMOTE_SUPPORT,
            "description": "Help the person understand, set up or troubleshoot Vitruvian Desktop Relay \
        using its official help articles. Use this when they ask about the relay, connecting or adding \
        computers, a computer that shows offline, installing or updating vrelay, signing in, adding the \
        relay to Claude or Gemini, Allow / Deny approvals, rules.toml, pausing, rate limits or the 90 \
        second call limit, or an error the relay itself may have caused. Search for guidance before \
        guessing or sending the person to support. It works even when every computer is offline. Search \
        with a few words about one problem; for a different problem, search again. Do not use it for \
        problems in the person's own code, files or commands. It returns the best matching articles (id, \
        title, summary and source link) and a support_case_id to give to \
        report_remote_support_outcome. Privacy: the relay does not record your search words. It records \
        only that a search happened, the ids of the articles it returned, and the case id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "A few words describing one problem or question, such as \"computer offline\".",
                    },
                    "kind": {
                        "type": "string",
                        "enum": ["question", "problem"],
                        "description": "\"problem\" when something is not working (troubleshooting articles rank a little higher); \"question\" when the person wants to learn or set something up. Optional.",
                    },
                },
                "required": ["query"],
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": false},
        }),
        json!({
            "name": READ_REMOTE_SUPPORT_ARTICLE,
            "description": "Get the complete text of one official Vitruvian Desktop Relay help article, so \
        you can guide the person accurately. Use it after search_remote_support when the summary lacks the \
        steps, requirements or details you need. Explain the actionable next steps and share the article's \
        source link. It works even when every computer is offline. Which article was read is recorded (its \
        id only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "article_id": {
                        "type": "string",
                        "description": "The article_id from a search_remote_support result.",
                    },
                },
                "required": ["article_id"],
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": false},
        }),
        json!({
            "name": REPORT_REMOTE_SUPPORT_OUTCOME,
            "description": "Record how a Vitruvian Desktop Relay problem from search_remote_support \
        ended. It stores only the outcome and which help articles were involved, so the team can improve the \
        help; it changes nothing in the person's account, devices or files. Use it after the person has \
        tried the suggested steps and the result is known: list_devices shows the computer online, a call \
        that failed before now works, the person says it works or still fails, or they stop troubleshooting. \
        Also use it when none of the articles answers the problem (still_blocked, article_not_relevant). Not \
        for questions that were simply answered, and not before the person has tried anything. If the \
        outcome changes later, record it again with the same support_case_id. Privacy: the resolution note \
        is not stored or logged; the relay keeps only the case id, the outcome and the article ids.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "support_case_id": {
                        "type": "string",
                        "description": "The support_case_id from the search_remote_support result.",
                    },
                    "outcome": {
                        "type": "string",
                        "enum": SUPPORT_OUTCOMES,
                        "description": "resolved: it works now. still_blocked: it still fails. article_not_relevant: none of the articles fit. gave_up: the person stopped troubleshooting.",
                    },
                    "resolution": {
                        "type": "string",
                        "maxLength": RESOLUTION_MAX_CHARS,
                        "description": "A short note on how it ended, in a sentence or two. It is not stored.",
                    },
                },
                "required": ["support_case_id", "outcome", "resolution"],
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false},
        }),
    ]
}

#[cfg(test)]
mod tests;
