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

//! Screen pairing for Vitruvian Hub (API v1.20).
//!
//! A screen on the network (a Nest Hub showing Vitruvian Hub, a tablet) has to
//! be allowed before it can answer Claude Code's questions. The screen shows a
//! six-digit code; Hub asks here, and the phone shows a "Let a screen answer
//! Claude?" card with the same code and Allow / Deny, the way a TV sign-in is
//! confirmed on a phone. The card is an ordinary question of kind `pair` in the
//! `QuestionBroker`, so the phone lists, draws and answers it like any other.
//! Hub polls for the decision; nothing here blocks.
//!
//! Loopback and the pairing token only: Hub runs on this Mac and already holds
//! the token. A pair question never reaches Claude Code: it has no hook waiting
//! on it, and `settle` never matches it (it has no session or tool).

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use vitruvian_remote_macagent_metrics::json::{JsonMap, JsonValue};
use vitruvian_remote_macagent_metrics::time_util::Timestamp;

use crate::a2ui::{spaced_code, ACTION_ALLOW, ACTION_DENY};
use crate::http_util::{is_loopback_addr, HttpRequest, HttpResponse};
use crate::notify::Notifier;
use crate::questions::{Question, QuestionBroker, Spec};

/// How long a pairing request waits for an answer (or the permission wait, if shorter).
pub const PAIR_WAIT: Duration = Duration::from_secs(120);
/// How long a decision stays readable after it was made, so a poll never misses it.
pub const DECIDED_KEEP: Duration = Duration::from_secs(300);
/// The most decisions kept at once; the oldest goes first.
const DECIDED_MAX: usize = 256;
/// The longest screen name shown on the card.
pub const SCREEN_MAX_RUNES: usize = 80;

pub const DECISION_PENDING: &str = "pending";
pub const DECISION_EXPIRED: &str = "expired";

struct Open {
    rx: Receiver<JsonValue>,
    expires: Instant,
}

#[derive(Default)]
struct State {
    open: HashMap<String, Open>,
    /// (id, decision, when), oldest first.
    decided: VecDeque<(String, &'static str, Instant)>,
}

/// The pairing requests Hub has made, and their decisions.
#[derive(Clone, Default)]
pub struct PairRegistry {
    state: Arc<Mutex<State>>,
}

fn decision_of(v: &JsonValue) -> &'static str {
    match v.as_str() {
        Some(ACTION_ALLOW) => ACTION_ALLOW,
        Some(ACTION_DENY) => ACTION_DENY,
        _ => DECISION_EXPIRED,
    }
}

impl PairRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parks a pairing request for the phone; None when the queue is full.
    pub fn ask(
        &self,
        questions: &QuestionBroker,
        screen: &str,
        code: &str,
        wait: Duration,
        now: Instant,
    ) -> Option<Question> {
        let mut st = self.state.lock().unwrap();
        Self::prune(&mut st, questions, now);
        let created = Timestamp::now();
        let expires_at = Timestamp::from_unix_nanos(created.unix_nanos() + wait.as_nanos() as i128);
        let expires = now + wait;
        let q = Question {
            id: String::new(),
            session_id: String::new(),
            project: String::new(),
            cwd: String::new(),
            spec: Spec::Pair {
                screen: screen.to_string(),
                code: code.to_string(),
            },
            tool: String::new(),
            tool_input: JsonValue::Null,
            created_at: created,
            expires_at,
            expires_instant: expires,
            // Nothing extends a pairing request.
            latest_instant: expires,
        };
        let (parked, rx) = questions.add(q)?;
        st.open.insert(parked.id.clone(), Open { rx, expires });
        Some(parked)
    }

    /// `pending`, `allow`, `deny` or `expired` (also for an unknown id).
    pub fn decision(&self, questions: &QuestionBroker, id: &str, now: Instant) -> &'static str {
        let mut st = self.state.lock().unwrap();
        Self::prune(&mut st, questions, now);
        if st.open.contains_key(id) {
            return DECISION_PENDING;
        }
        st.decided
            .iter()
            .find(|(d, _, _)| d == id)
            .map_or(DECISION_EXPIRED, |(_, decision, _)| decision)
    }

    /// Withdraws a request (the Mac answered first). Idempotent.
    pub fn cancel(&self, questions: &QuestionBroker, id: &str, now: Instant) {
        let mut st = self.state.lock().unwrap();
        if st.open.remove(id).is_some() {
            questions.drop_req(id);
        }
        Self::prune(&mut st, questions, now);
    }

    /// Moves answered requests to `decided`, drops expired ones from the
    /// broker (no hook is waiting to do it), and forgets old decisions.
    fn prune(st: &mut State, questions: &QuestionBroker, now: Instant) {
        let ids: Vec<String> = st.open.keys().cloned().collect();
        for id in ids {
            let open = &st.open[&id];
            match open.rx.try_recv() {
                Ok(v) => {
                    st.open.remove(&id);
                    st.decided.push_back((id, decision_of(&v), now));
                }
                Err(TryRecvError::Empty) if now < open.expires => {}
                Err(_) => {
                    st.open.remove(&id);
                    questions.drop_req(&id);
                }
            }
        }
        while st
            .decided
            .front()
            .is_some_and(|(_, _, at)| now.duration_since(*at) > DECIDED_KEEP)
            || st.decided.len() > DECIDED_MAX
        {
            st.decided.pop_front();
        }
    }
}

fn obj(pairs: Vec<(&str, JsonValue)>) -> JsonValue {
    let mut m = JsonMap::new();
    for (k, v) in pairs {
        m.insert(k, v);
    }
    JsonValue::Object(m)
}

fn loopback_only(req: &HttpRequest) -> Result<(), HttpResponse> {
    if is_loopback_addr(&req.remote_addr) {
        Ok(())
    } else {
        Err(HttpResponse::json_error(
            403,
            "screen pairing is loopback-only",
        ))
    }
}

/// The screen's name as shown on the card: trimmed, 1–80 characters, no control characters.
pub fn check_screen(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("screen is required".to_string());
    }
    if name.chars().count() > SCREEN_MAX_RUNES {
        return Err(format!(
            "screen is longer than {SCREEN_MAX_RUNES} characters"
        ));
    }
    if name.chars().any(char::is_control) {
        return Err("screen has a control character".to_string());
    }
    Ok(name.to_string())
}

/// Exactly six ASCII digits.
pub fn check_code(raw: &str) -> Result<String, String> {
    if raw.len() == 6 && raw.bytes().all(|b| b.is_ascii_digit()) {
        Ok(raw.to_string())
    } else {
        Err("code must be exactly six digits".to_string())
    }
}

/// `POST /v1/hub/pair` (act tier, loopback): `{"screen", "code"}` →
/// `{"id", "expires_at"}`. The phone lists it at once.
pub fn handle_pair_ask(
    req: &HttpRequest,
    questions: &QuestionBroker,
    pairs: &PairRegistry,
    permission_wait: Duration,
    notifier: Option<&Notifier>,
) -> HttpResponse {
    if let Err(resp) = loopback_only(req) {
        return resp;
    }
    let parsed = match req.json() {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    let screen = match check_screen(parsed.get_str("screen")) {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    let code = match check_code(parsed.get_str("code")) {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    let wait = PAIR_WAIT.min(permission_wait);
    let Some(q) = pairs.ask(questions, &screen, &code, wait, Instant::now()) else {
        return HttpResponse::json_error(503, "too many questions waiting; try again shortly");
    };
    if let Some(n) = notifier {
        let n = n.clone();
        let (id, title, code) = (
            q.id.clone(),
            q.spec.notification_title(),
            spaced_code(&code),
        );
        std::thread::spawn(move || {
            n.notify(
                crate::notify::KIND_QUESTIONS,
                &format!("hub-pair-{id}"),
                &title,
                &format!("Allow it only if it shows {code}"),
                "high",
                "tv",
                "vitruvian-remote://apps/claude",
            );
        });
    }
    HttpResponse::json(
        200,
        &obj(vec![
            ("id", JsonValue::String(q.id)),
            (
                "expires_at",
                JsonValue::String(q.expires_at.to_rfc3339_nano()),
            ),
        ]),
    )
}

/// `GET /v1/hub/pair?id=q-…` (act tier, loopback) → `{"decision"}`.
pub fn handle_pair_status(
    req: &HttpRequest,
    questions: &QuestionBroker,
    pairs: &PairRegistry,
) -> HttpResponse {
    if let Err(resp) = loopback_only(req) {
        return resp;
    }
    let id = req.query_param("id").unwrap_or_default();
    let decision = pairs.decision(questions, &id, Instant::now());
    HttpResponse::json(
        200,
        &obj(vec![("decision", JsonValue::String(decision.to_string()))]),
    )
}

/// `POST /v1/hub/pair/cancel` (act tier, loopback): `{"id"}` → `{}`.
pub fn handle_pair_cancel(
    req: &HttpRequest,
    questions: &QuestionBroker,
    pairs: &PairRegistry,
) -> HttpResponse {
    if let Err(resp) = loopback_only(req) {
        return resp;
    }
    let parsed = match req.json() {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    let id = parsed.get_str("id");
    if id.is_empty() {
        return HttpResponse::json_error(400, "id is required");
    }
    pairs.cancel(questions, id, Instant::now());
    HttpResponse::json(200, &JsonValue::Object(JsonMap::new()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::questions::KIND_PAIR;

    #[test]
    fn test_screen_and_code_checks() {
        assert_eq!(check_screen("  Lake Office  ").unwrap(), "Lake Office");
        assert!(check_screen("").is_err());
        assert!(check_screen("   ").is_err());
        assert!(check_screen(&"x".repeat(81)).is_err());
        assert_eq!(check_screen(&"é".repeat(80)).unwrap().chars().count(), 80);
        assert!(check_screen("Lake\nOffice").is_err());
        assert_eq!(check_code("000123").unwrap(), "000123");
        for bad in ["", "12345", "1234567", "12345a", "１２３４５６", " 12345"] {
            assert!(check_code(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn test_a_request_expires_and_leaves_the_queue() {
        let qs = QuestionBroker::starting_at(0);
        let pairs = PairRegistry::new();
        let t0 = Instant::now();
        let q = pairs
            .ask(&qs, "Lake", "482917", Duration::from_secs(2), t0)
            .unwrap();
        assert_eq!(q.spec.kind(), KIND_PAIR);
        assert_eq!(pairs.decision(&qs, &q.id, t0), DECISION_PENDING);
        assert_eq!(qs.len(), 1);
        let later = t0 + Duration::from_secs(3);
        assert_eq!(pairs.decision(&qs, &q.id, later), DECISION_EXPIRED);
        // Nothing else drops it: the registry must, or the queue fills up.
        assert_eq!(qs.len(), 0);
    }

    #[test]
    fn test_a_decision_is_kept_five_minutes_then_forgotten() {
        let qs = QuestionBroker::starting_at(0);
        let pairs = PairRegistry::new();
        let t0 = Instant::now();
        let q = pairs
            .ask(&qs, "Lake", "482917", Duration::from_secs(60), t0)
            .unwrap();
        qs.answer(&q.id, JsonValue::String("allow".into()), t0)
            .unwrap();
        assert_eq!(
            pairs.decision(&qs, &q.id, t0 + Duration::from_secs(1)),
            ACTION_ALLOW
        );
        assert_eq!(
            pairs.decision(&qs, &q.id, t0 + Duration::from_secs(299)),
            ACTION_ALLOW
        );
        assert_eq!(
            pairs.decision(&qs, &q.id, t0 + Duration::from_secs(302)),
            DECISION_EXPIRED
        );
    }

    #[test]
    fn test_the_queue_cap_is_respected() {
        let qs = QuestionBroker::starting_at(0);
        let pairs = PairRegistry::new();
        let now = Instant::now();
        let mut made = 0;
        while pairs
            .ask(&qs, "S", "123456", Duration::from_secs(60), now)
            .is_some()
        {
            made += 1;
            assert!(made <= 64);
        }
        assert_eq!(made, 64);
    }
}
