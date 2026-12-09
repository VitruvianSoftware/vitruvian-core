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
// SPDX-License-Identifier: MIT

//! Direct PagerDuty REST API v2 backend for User API Tokens (`Token token=...`).
//!
//! PagerDuty's hosted remote MCP endpoint (`https://mcp.pagerduty.com/mcp`) only
//! accepts OAuth 2.1 Bearer tokens, so static User API Tokens created under
//! My Profile > User Settings > API Access talk to `https://api.pagerduty.com`
//! instead while presenting the exact same MCP tool surface to `pdctl`.

use crate::actions::valid_id;
use crate::auth::pct;
use crate::config;
use crate::remote_mcp::{http_agent, Backend, McpError, ToolInfo};
use crate::util;
use serde_json::{json, Map, Value};
use std::io::Read;
use std::sync::Mutex;

const MAX_BODY: u64 = 16 * 1024 * 1024;
const PD_ACCEPT: &str = "application/vnd.pagerduty+json;version=2";

#[derive(Clone)]
enum VerifiedState {
    Unknown,
    User(Value),
    AccountKey {
        user: Option<Value>,
        email: Option<String>,
    },
}

pub struct RestBackend {
    api_base: String,
    auth: String,
    configured_from_email: Option<String>,
    agent: ureq::Agent,
    verified: Mutex<VerifiedState>,
    tools: Vec<ToolInfo>,
}

impl RestBackend {
    pub fn new(api_base: &str, auth: String) -> Result<Self, McpError> {
        if !config::endpoint_allowed(api_base) {
            return Err(McpError::Refused(format!(
                "refusing API base {api_base}: it must be https:// (or http:// on loopback)"
            )));
        }
        let allow_http = api_base.starts_with("http://");
        Ok(Self {
            api_base: api_base.trim_end_matches('/').to_string(),
            auth,
            configured_from_email: None,
            agent: http_agent(allow_http),
            verified: Mutex::new(VerifiedState::Unknown),
            tools: tool_definitions(),
        })
    }

    pub fn with_from_email(mut self, from_email: Option<String>) -> Self {
        self.configured_from_email = from_email
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self
    }

    pub fn api_base(&self) -> &str {
        &self.api_base
    }

    fn secret(&self) -> Option<&str> {
        self.auth.rsplit(['=', ' ']).next()
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        from: Option<&str>,
    ) -> Result<Value, McpError> {
        let url = format!("{}{}", self.api_base, path);
        let mut req = self
            .agent
            .request(method, &url)
            .set("Authorization", &self.auth)
            .set("Accept", PD_ACCEPT);
        if body.is_some() {
            req = req.set("Content-Type", "application/json");
        }
        if let Some(email) = from.filter(|e| !e.is_empty()) {
            req = req.set("From", email);
        }
        let resp = match body {
            Some(v) => req.send_string(&v.to_string()),
            None => req.call(),
        };
        let resp = match resp {
            Ok(r) => r,
            Err(ureq::Error::Status(code, r)) => {
                let www = r.header("www-authenticate").unwrap_or("").to_string();
                let text = r
                    .into_string()
                    .unwrap_or_default()
                    .chars()
                    .take(400)
                    .collect::<String>();
                let scrubbed = util::scrub(&text, self.secret());
                if code == 401 || code == 403 {
                    let detail = if !scrubbed.trim().is_empty() {
                        scrubbed
                    } else if !www.is_empty() {
                        www
                    } else {
                        format!("HTTP {code}")
                    };
                    return Err(McpError::Unauthorized(detail));
                }
                return Err(McpError::Http(code, scrubbed));
            }
            Err(ureq::Error::Transport(t)) => {
                return Err(McpError::Transport(util::scrub(
                    &t.to_string(),
                    self.secret(),
                )));
            }
        };
        let mut text = String::new();
        resp.into_reader()
            .take(MAX_BODY)
            .read_to_string(&mut text)
            .map_err(|e| McpError::Transport(e.to_string()))?;
        if text.trim().is_empty() {
            return Ok(json!({}));
        }
        serde_json::from_str(&text)
            .map_err(|e| McpError::Protocol(format!("invalid JSON from PagerDuty REST API: {e}")))
    }

    fn resolve_account_user(&self) -> (Option<Value>, Option<String>) {
        let configured = self.configured_from_email.clone().or_else(|| {
            std::env::var("PAGERDUTY_FROM_EMAIL")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });
        if let Some(target) = configured {
            let path = format!("/users?query={}&limit=5", pct(&target));
            let matched = self
                .request("GET", &path, None, None)
                .ok()
                .and_then(|v| v.get("users").and_then(Value::as_array).cloned())
                .and_then(|users| {
                    users.into_iter().find(|u| {
                        util::str_field(u, "email").is_some_and(|e| e.eq_ignore_ascii_case(&target))
                    })
                });
            return (matched, Some(target));
        }
        if let Ok(v) = self.request("GET", "/users?limit=2", None, None) {
            if let Some(arr) = v.get("users").and_then(Value::as_array) {
                if arr.len() == 1 {
                    let u = arr[0].clone();
                    let email = util::str_field(&u, "email").map(str::to_string);
                    return (Some(u), email);
                }
            }
        }
        (None, None)
    }

    fn verify_once(&self) -> Result<VerifiedState, McpError> {
        let cached = self.verified.lock().unwrap().clone();
        match cached {
            VerifiedState::User(_) | VerifiedState::AccountKey { .. } => return Ok(cached),
            VerifiedState::Unknown => {}
        }
        let state = match self.request("GET", "/users/me", None, None) {
            Ok(v) => VerifiedState::User(v),
            Err(McpError::Unauthorized(_)) | Err(McpError::Http(400 | 404, _)) => {
                self.request("GET", "/abilities", None, None)?;
                let (user, email) = self.resolve_account_user();
                VerifiedState::AccountKey { user, email }
            }
            Err(e) => return Err(e),
        };
        *self.verified.lock().unwrap() = state.clone();
        Ok(state)
    }

    fn require_write_from(&self) -> Result<Option<String>, McpError> {
        match self.verify_once()? {
            VerifiedState::User(v) => {
                let user = v.get("user").unwrap_or(&v);
                Ok(util::str_field(user, "email").map(str::to_string))
            }
            VerifiedState::AccountKey { email, .. } => {
                if let Some(e) = email {
                    return Ok(Some(e));
                }
                if let Ok(env_email) = std::env::var("PAGERDUTY_FROM_EMAIL") {
                    let trimmed = env_email.trim();
                    if !trimmed.is_empty() {
                        return Ok(Some(trimmed.to_string()));
                    }
                }
                Err(McpError::Refused(
                    "PagerDuty General Access API keys require a From email for writes on multi-user accounts: run `pdctl settings --from-email <your-pagerduty-email>` (or set PAGERDUTY_FROM_EMAIL)".to_string(),
                ))
            }
            VerifiedState::Unknown => Ok(None),
        }
    }
}

impl Backend for RestBackend {
    fn tools(&self) -> Result<Vec<ToolInfo>, McpError> {
        self.verify_once()?;
        Ok(self.tools.clone())
    }

    fn call(&self, name: &str, args: Value) -> Result<Value, McpError> {
        let m = args.as_object().cloned().unwrap_or_default();
        let payload = match name {
            "get_user_data" | "get_current_user" => match self.verify_once()? {
                VerifiedState::User(v) => v,
                VerifiedState::AccountKey { user: Some(u), .. } => {
                    json!({"user": u, "key_type": "general_access"})
                }
                VerifiedState::AccountKey { user: None, .. } => {
                    json!({"user": Value::Null, "key_type": "general_access"})
                }
                VerifiedState::Unknown => Value::Null,
            },
            "list_incidents" => self.list_incidents(&m)?,
            "get_incident" => {
                let id = require_id(&m)?;
                self.request("GET", &format!("/incidents/{id}"), None, None)?
            }
            "list_alerts_from_incident" | "list_incident_alerts" => {
                let id = require_id(&m)?;
                let mut qs = QueryBuilder::new();
                qs.add_opt_u64("limit", m.get("limit"));
                qs.add_opt_u64("offset", m.get("offset"));
                self.request(
                    "GET",
                    &format!("/incidents/{id}/alerts{}", qs.finish()),
                    None,
                    None,
                )?
            }
            "list_incident_notes" => {
                let id = require_id(&m)?;
                self.request("GET", &format!("/incidents/{id}/notes"), None, None)?
            }
            "list_services" => {
                let mut qs = QueryBuilder::new();
                qs.add_opt_str("query", m.get("query"));
                qs.add_opt_u64("limit", m.get("limit"));
                qs.add_opt_u64("offset", m.get("offset"));
                self.request("GET", &format!("/services{}", qs.finish()), None, None)?
            }
            "list_oncalls" => {
                let mut qs = QueryBuilder::new();
                qs.add_opt_bool("earliest", m.get("earliest"));
                qs.add_opt_u64("limit", m.get("limit"));
                qs.add_opt_u64("offset", m.get("offset"));
                qs.add_array("schedule_ids[]", m.get("schedule_ids"));
                qs.add_array("user_ids[]", m.get("user_ids"));
                self.request("GET", &format!("/oncalls{}", qs.finish()), None, None)?
            }
            "list_log_entries" => {
                let mut qs = QueryBuilder::new();
                qs.add_opt_u64("limit", m.get("limit"));
                qs.add_opt_u64("offset", m.get("offset"));
                qs.add_opt_bool("is_overview", m.get("is_overview"));
                let path = match m
                    .get("incident_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    Some(id) => {
                        check_id(id)?;
                        format!("/incidents/{id}/log_entries{}", qs.finish())
                    }
                    None => format!("/log_entries{}", qs.finish()),
                };
                self.request("GET", &path, None, None)?
            }
            "manage_incidents" => self.manage_incidents(&m)?,
            "add_note_to_incident" | "create_incident_note" | "add_incident_note" => {
                let id = require_id(&m)?;
                let content = m
                    .get("note")
                    .or_else(|| m.get("content"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| McpError::Refused("note content is required".to_string()))?;
                let from = self.require_write_from()?;
                self.request(
                    "POST",
                    &format!("/incidents/{id}/notes"),
                    Some(&json!({"note": {"content": content}})),
                    from.as_deref(),
                )?
            }
            other => {
                return Err(McpError::Protocol(format!(
                    "REST backend does not support tool {other:?}"
                )));
            }
        };
        Ok(mcp_tool_result(&payload))
    }

    fn rest_snooze(&self, incident_id: &str, seconds: u64) -> Result<Value, McpError> {
        check_id(incident_id)?;
        let from = self.require_write_from()?;
        self.request(
            "POST",
            &format!("/incidents/{incident_id}/snooze"),
            Some(&json!({"duration": seconds})),
            from.as_deref(),
        )
    }
}

impl RestBackend {
    fn list_incidents(&self, m: &Map<String, Value>) -> Result<Value, McpError> {
        let mut qs = QueryBuilder::new();
        let statuses = m.get("status").or_else(|| m.get("statuses"));
        qs.add_array("statuses[]", statuses);
        qs.add_array("service_ids[]", m.get("service_ids"));
        qs.add_array("urgencies[]", m.get("urgencies"));
        qs.add_opt_str("since", m.get("since"));
        qs.add_opt_str("until", m.get("until"));
        qs.add_opt_u64("limit", m.get("limit"));
        qs.add_opt_u64("offset", m.get("offset"));
        self.request("GET", &format!("/incidents{}", qs.finish()), None, None)
    }

    fn manage_incidents(&self, m: &Map<String, Value>) -> Result<Value, McpError> {
        let mut ids: Vec<String> = Vec::new();
        if let Some(arr) = m.get("incident_ids").and_then(Value::as_array) {
            for item in arr {
                if let Some(id) = item.as_str() {
                    check_id(id)?;
                    ids.push(id.to_string());
                }
            }
        }
        if ids.is_empty() {
            ids.push(require_id(m)?);
        }
        let mut inc = Map::new();
        inc.insert(
            "type".to_string(),
            Value::String("incident_reference".to_string()),
        );
        if let Some(st) = m.get("status").and_then(Value::as_str) {
            inc.insert("status".to_string(), Value::String(st.to_string()));
        }
        if let Some(lvl) = m.get("escalation_level").and_then(Value::as_u64) {
            inc.insert("escalation_level".to_string(), json!(lvl));
        }
        if let Some(assign) = extract_assignments(m) {
            inc.insert("assignments".to_string(), Value::Array(assign));
        }
        let body = json!({"incident": Value::Object(inc)});
        let from = self.require_write_from()?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let v = self.request(
                "PUT",
                &format!("/incidents/{id}"),
                Some(&body),
                from.as_deref(),
            )?;
            out.push(v.get("incident").cloned().unwrap_or(v));
        }
        if out.len() == 1 {
            Ok(json!({"incident": out.into_iter().next().unwrap()}))
        } else {
            Ok(json!({"incidents": out}))
        }
    }
}

fn extract_assignments(m: &Map<String, Value>) -> Option<Vec<Value>> {
    if let Some(Value::Array(arr)) = m.get("assignments") {
        return Some(arr.clone());
    }
    let val = m
        .get("assignment")
        .or_else(|| m.get("assignement"))
        .and_then(Value::as_object)?;
    if let Some(uids) = val.get("user_ids").and_then(Value::as_array) {
        let items: Vec<Value> = uids
            .iter()
            .filter_map(Value::as_str)
            .map(|uid| {
                json!({
                    "assignee": {
                        "id": uid,
                        "type": "user_reference"
                    }
                })
            })
            .collect();
        if !items.is_empty() {
            return Some(items);
        }
    }
    if let Some(assignee) = val.get("assignee") {
        return Some(vec![json!({"assignee": assignee})]);
    }
    None
}

fn check_id(id: &str) -> Result<(), McpError> {
    if !valid_id(id) {
        return Err(McpError::Refused(format!("invalid incident id {id:?}")));
    }
    Ok(())
}

fn require_id(m: &Map<String, Value>) -> Result<String, McpError> {
    let id = m
        .get("incident_id")
        .or_else(|| m.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    check_id(id)?;
    Ok(id.to_string())
}

fn mcp_tool_result(payload: &Value) -> Value {
    json!({
        "content": [{"type": "text", "text": serde_json::to_string_pretty(payload).unwrap_or_default()}],
        "structuredContent": payload,
    })
}

struct QueryBuilder {
    pairs: Vec<(String, String)>,
}

impl QueryBuilder {
    fn new() -> Self {
        Self { pairs: Vec::new() }
    }

    fn add(&mut self, k: &str, v: &str) {
        self.pairs.push((pct(k), pct(v)));
    }

    fn add_opt_str(&mut self, k: &str, v: Option<&Value>) {
        if let Some(s) = v.and_then(Value::as_str).filter(|s| !s.is_empty()) {
            self.add(k, s);
        }
    }

    fn add_opt_u64(&mut self, k: &str, v: Option<&Value>) {
        if let Some(n) = v.and_then(Value::as_u64) {
            self.add(k, &n.to_string());
        }
    }

    fn add_opt_bool(&mut self, k: &str, v: Option<&Value>) {
        if let Some(b) = v.and_then(Value::as_bool) {
            self.add(k, if b { "true" } else { "false" });
        }
    }

    fn add_array(&mut self, k: &str, v: Option<&Value>) {
        let Some(v) = v else { return };
        match v {
            Value::Array(arr) => {
                for item in arr {
                    if let Some(s) = item.as_str().filter(|s| !s.is_empty()) {
                        self.add(k, s);
                    }
                }
            }
            Value::String(s) if !s.is_empty() => self.add(k, s),
            _ => {}
        }
    }

    fn finish(self) -> String {
        if self.pairs.is_empty() {
            return String::new();
        }
        let body: Vec<String> = self
            .pairs
            .into_iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        format!("?{}", body.join("&"))
    }
}

fn tool_def(
    name: &str,
    description: &str,
    schema: Value,
    read_only: bool,
    destructive: bool,
) -> ToolInfo {
    ToolInfo::from_value(&json!({
        "name": name,
        "description": description,
        "inputSchema": schema,
        "annotations": {
            "readOnlyHint": read_only,
            "destructiveHint": destructive,
        }
    }))
    .expect("valid static tool definition")
}

fn tool_definitions() -> Vec<ToolInfo> {
    vec![
        tool_def(
            "get_user_data",
            "Get the signed-in PagerDuty user profile via REST API v2.",
            json!({"type": "object", "properties": {}}),
            true,
            false,
        ),
        tool_def(
            "list_incidents",
            "List PagerDuty incidents via REST API v2.",
            json!({
                "type": "object",
                "properties": {
                    "statuses": {"type": "array", "items": {"type": "string"}},
                    "service_ids": {"type": "array", "items": {"type": "string"}},
                    "urgencies": {"type": "array", "items": {"type": "string"}},
                    "since": {"type": "string"},
                    "until": {"type": "string"},
                    "limit": {"type": "integer"},
                    "offset": {"type": "integer"}
                }
            }),
            true,
            false,
        ),
        tool_def(
            "get_incident",
            "Get a single PagerDuty incident by ID via REST API v2.",
            json!({
                "type": "object",
                "properties": {"incident_id": {"type": "string"}},
                "required": ["incident_id"]
            }),
            true,
            false,
        ),
        tool_def(
            "list_alerts_from_incident",
            "List alerts attached to an incident via REST API v2.",
            json!({
                "type": "object",
                "properties": {
                    "incident_id": {"type": "string"},
                    "limit": {"type": "integer"},
                    "offset": {"type": "integer"}
                },
                "required": ["incident_id"]
            }),
            true,
            false,
        ),
        tool_def(
            "list_incident_notes",
            "List notes on an incident via REST API v2.",
            json!({
                "type": "object",
                "properties": {"incident_id": {"type": "string"}},
                "required": ["incident_id"]
            }),
            true,
            false,
        ),
        tool_def(
            "list_services",
            "List PagerDuty services via REST API v2.",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string"},
                    "limit": {"type": "integer"},
                    "offset": {"type": "integer"}
                }
            }),
            true,
            false,
        ),
        tool_def(
            "list_oncalls",
            "List active on-call entries via REST API v2.",
            json!({
                "type": "object",
                "properties": {
                    "earliest": {"type": "boolean"},
                    "schedule_ids": {"type": "array", "items": {"type": "string"}},
                    "user_ids": {"type": "array", "items": {"type": "string"}},
                    "limit": {"type": "integer"},
                    "offset": {"type": "integer"}
                }
            }),
            true,
            false,
        ),
        tool_def(
            "list_log_entries",
            "List incident or global timeline log entries via REST API v2.",
            json!({
                "type": "object",
                "properties": {
                    "incident_id": {"type": "string"},
                    "is_overview": {"type": "boolean"},
                    "limit": {"type": "integer"},
                    "offset": {"type": "integer"}
                }
            }),
            true,
            false,
        ),
        tool_def(
            "manage_incidents",
            "Acknowledge, resolve, escalate, or reassign incidents via REST API v2.",
            json!({
                "type": "object",
                "properties": {
                    "incident_ids": {"type": "array", "items": {"type": "string"}},
                    "status": {"type": "string"},
                    "escalation_level": {"type": "integer"},
                    "assignment": {"type": "object"}
                },
                "required": ["incident_ids"]
            }),
            false,
            true,
        ),
        tool_def(
            "add_note_to_incident",
            "Add a note to a PagerDuty incident via REST API v2.",
            json!({
                "type": "object",
                "properties": {
                    "incident_id": {"type": "string"},
                    "note": {"type": "string"}
                },
                "required": ["incident_id", "note"]
            }),
            false,
            false,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::{build_snapshot, normalize_action, run_action, ActionParams, Ctx};
    use crate::config::{Config, Paths};
    use crate::remote_mcp::mock;
    use crate::util::testutil::temp_dir;
    use std::sync::{Arc, Mutex};

    fn rest_mock(
        log: Arc<Mutex<Vec<(String, String, String, Option<String>)>>>,
        reject: bool,
    ) -> mock::Server {
        mock::start(Arc::new(move |req: &mock::Request| {
            log.lock().unwrap().push((
                req.method.clone(),
                req.path.clone(),
                req.body.clone(),
                req.headers.get("from").cloned(),
            ));
            if reject
                || req.headers.get("authorization").map(String::as_str)
                    != Some("Token token=u+rest_tok_123456")
            {
                return mock::Response {
                    status: 401,
                    headers: vec![("Content-Type".into(), "application/json".into())],
                    body: json!({"error":{"message":"Your account does not have the abilities to perform this action","code":2006}}).to_string(),
                };
            }
            let json = |v: Value| mock::Response {
                status: 200,
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: v.to_string(),
            };
            match (req.method.as_str(), req.path.as_str()) {
                ("GET", "/users/me") => json(json!({
                    "user": {"id": "U1", "name": "James SRE", "email": "james@example.com"}
                })),
                ("GET", p) if p.starts_with("/incidents?") || p == "/incidents" => json(json!({
                    "incidents": [{
                        "id": "Q1REST",
                        "incident_number": 99,
                        "title": "High error rate on payments",
                        "status": "triggered",
                        "urgency": "high",
                        "service": {"id": "S1", "summary": "payments"},
                        "html_url": "https://example.pagerduty.com/incidents/Q1REST",
                        "created_at": "2026-12-09T01:00:00Z",
                        "updated_at": "2026-12-09T01:05:00Z",
                        "assignments": [],
                        "escalation_policy": {"id": "EP1", "summary": "Payments Primary"}
                    }]
                })),
                ("GET", "/incidents/Q1REST") => json(json!({
                    "incident": {"id": "Q1REST", "title": "High error rate on payments", "status": "triggered"}
                })),
                ("GET", p) if p.starts_with("/incidents/Q1REST/alerts") => json(json!({
                    "alerts": [{"id": "A1", "summary": "5xx spike"}]
                })),
                ("GET", p) if p.starts_with("/services") => json(json!({
                    "services": [{"id": "S1", "name": "payments", "status": "critical"}]
                })),
                ("GET", p) if p.starts_with("/oncalls") => json(json!({
                    "oncalls": [{
                        "user": {"id": "U1", "summary": "James SRE"},
                        "schedule": {"id": "SCH1", "summary": "Primary"},
                        "escalation_policy": {"id": "EP1", "summary": "Payments Primary"},
                        "escalation_level": 1,
                        "start": "2026-12-09T00:00:00Z",
                        "end": "2026-12-10T00:00:00Z"
                    }]
                })),
                ("PUT", "/incidents/Q1REST") => json(json!({
                    "incident": {"id": "Q1REST", "status": "acknowledged"}
                })),
                ("POST", "/incidents/Q1REST/notes") => json(json!({
                    "note": {"id": "N1", "content": "checked"}
                })),
                ("POST", "/incidents/Q1REST/snooze") => json(json!({
                    "incident": {"id": "Q1REST", "status": "snoozed"}
                })),
                _ => mock::Response {
                    status: 404,
                    headers: vec![],
                    body: String::new(),
                },
            }
        }))
    }

    #[test]
    fn rest_backend_verifies_token_builds_snapshot_and_runs_actions() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let server = rest_mock(log.clone(), false);
        let backend =
            RestBackend::new(&server.url, "Token token=u+rest_tok_123456".into()).unwrap();

        let tools = backend.tools().unwrap();
        assert_eq!(tools.len(), 10);

        let dir = temp_dir("rest-backend");
        let ctx = Ctx {
            paths: Paths::at(dir.join("home")),
            cfg: Config {
                api_base: Some(server.url.clone()),
                ..Config::default()
            },
            cwd: dir,
        };
        let snap = build_snapshot(&backend, &ctx).unwrap();
        assert_eq!(snap["user"]["name"], "James SRE");
        assert_eq!(snap["incidents"][0]["id"], "Q1REST");
        assert_eq!(snap["oncalls"][0]["is_me"], true);
        assert_eq!(snap["services"][0]["name"], "payments");

        let ack = run_action(
            &ctx,
            &backend,
            &ActionParams {
                action: normalize_action("ack").unwrap().into(),
                incident_id: "Q1REST".into(),
                ..Default::default()
            },
            "cli",
        );
        assert_eq!(ack["ok"], true);

        let note = run_action(
            &ctx,
            &backend,
            &ActionParams {
                action: normalize_action("note").unwrap().into(),
                incident_id: "Q1REST".into(),
                note: Some("investigating".into()),
                ..Default::default()
            },
            "cli",
        );
        assert_eq!(note["ok"], true);

        let snz = run_action(
            &ctx,
            &backend,
            &ActionParams {
                action: normalize_action("snooze").unwrap().into(),
                incident_id: "Q1REST".into(),
                minutes: Some(30),
                ..Default::default()
            },
            "cli",
        );
        assert_eq!(snz["ok"], true);

        let calls = log.lock().unwrap();
        let put = calls.iter().find(|c| c.0 == "PUT").unwrap();
        assert_eq!(put.3.as_deref(), Some("james@example.com"));
        assert!(put.2.contains("acknowledged"));
    }

    #[test]
    fn rest_backend_reports_401_without_leaking_token() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let server = rest_mock(log, true);
        let secret = "u+rest_secret_never_print";
        let backend = RestBackend::new(&server.url, format!("Token token={secret}")).unwrap();
        let err = backend.tools().unwrap_err();
        assert!(matches!(err, McpError::Unauthorized(_)));
        assert!(!err.to_string().contains(secret));
    }

    #[test]
    fn rest_backend_supports_general_access_key_via_abilities_fallback() {
        let server = mock::start(Arc::new(|req| {
            let json_resp = |status: u16, body: Value| mock::Response {
                status,
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: body.to_string(),
            };
            match (req.method.as_str(), req.path.as_str()) {
                ("GET", "/users/me") => mock::Response {
                    status: 401,
                    headers: vec![],
                    body: String::new(),
                },
                ("GET", "/abilities") => json_resp(200, json!({"abilities": ["read_only"]})),
                ("GET", p) if p.starts_with("/users?limit=2") => json_resp(
                    200,
                    json!({"users": [
                        {"id": "U1", "name": "Alice", "email": "alice@example.com"},
                        {"id": "U2", "name": "Bob", "email": "bob@example.com"}
                    ]}),
                ),
                ("GET", p) if p.starts_with("/incidents") => json_resp(
                    200,
                    json!({"incidents": [{
                        "id": "Q2ACCT",
                        "incident_number": 7,
                        "title": "API latency",
                        "status": "triggered",
                        "urgency": "low",
                        "service": {"id": "S1", "summary": "api"}
                    }]}),
                ),
                ("GET", p) if p.starts_with("/services") => json_resp(
                    200,
                    json!({"services": [{"id": "S1", "name": "api", "status": "active"}]}),
                ),
                ("GET", p) if p.starts_with("/oncalls") => json_resp(200, json!({"oncalls": []})),
                _ => json_resp(404, json!({})),
            }
        }));
        let backend =
            RestBackend::new(&server.url, "Token token=account_key_123456".into()).unwrap();
        let tools = backend.tools().unwrap();
        assert_eq!(tools.len(), 10);

        let dir = temp_dir("rest-account-key");
        let ctx = Ctx {
            paths: Paths::at(dir.join("home")),
            cfg: Config {
                api_base: Some(server.url.clone()),
                ..Config::default()
            },
            cwd: dir,
        };
        let snap = build_snapshot(&backend, &ctx).unwrap();
        assert!(snap["user"].is_null());
        assert_eq!(snap["incidents"][0]["id"], "Q2ACCT");
        assert_eq!(snap["services"][0]["name"], "api");

        let ack = run_action(
            &ctx,
            &backend,
            &ActionParams {
                action: normalize_action("ack").unwrap().into(),
                incident_id: "Q2ACCT".into(),
                ..Default::default()
            },
            "cli",
        );
        assert_eq!(ack["ok"], false);
        assert!(ack["error"].as_str().unwrap().contains("--from-email"));
    }

    #[test]
    fn rest_backend_auto_discovers_single_user_for_general_access_key() {
        let captured_from = Arc::new(Mutex::new(None::<String>));
        let from_cap = captured_from.clone();
        let server = mock::start(Arc::new(move |req| {
            let json_resp = |status: u16, body: Value| mock::Response {
                status,
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: body.to_string(),
            };
            if let Some(f) = req.headers.get("from") {
                *from_cap.lock().unwrap() = Some(f.clone());
            }
            match (req.method.as_str(), req.path.as_str()) {
                ("GET", "/users/me") => json_resp(
                    400,
                    json!({"error": {"message": "User must be specified", "code": 2001}}),
                ),
                ("GET", "/abilities") => json_resp(200, json!({"abilities": ["read_only"]})),
                ("GET", p) if p.starts_with("/users?limit=2") => json_resp(
                    200,
                    json!({"users": [{
                        "id": "PGBN8LZ",
                        "name": "James Nguyen",
                        "email": "james@vitruviansoftware.dev"
                    }]}),
                ),
                ("GET", p) if p.starts_with("/incidents") => json_resp(
                    200,
                    json!({"incidents": [{
                        "id": "Q2ACCT",
                        "incident_number": 7,
                        "title": "API latency",
                        "status": "triggered",
                        "urgency": "low",
                        "service": {"id": "S1", "summary": "api"}
                    }]}),
                ),
                ("GET", p) if p.starts_with("/services") => json_resp(
                    200,
                    json!({"services": [{"id": "S1", "name": "api", "status": "active"}]}),
                ),
                ("GET", p) if p.starts_with("/oncalls") => json_resp(200, json!({"oncalls": []})),
                ("PUT", "/incidents/Q2ACCT") => json_resp(
                    200,
                    json!({"incident": {"id": "Q2ACCT", "status": "acknowledged"}}),
                ),
                _ => json_resp(404, json!({})),
            }
        }));
        let backend =
            RestBackend::new(&server.url, "Token token=account_key_123456".into()).unwrap();
        let dir = temp_dir("rest-single-user");
        let ctx = Ctx {
            paths: Paths::at(dir.join("home")),
            cfg: Config {
                api_base: Some(server.url.clone()),
                ..Config::default()
            },
            cwd: dir,
        };
        let snap = build_snapshot(&backend, &ctx).unwrap();
        assert_eq!(snap["user"]["email"], "james@vitruviansoftware.dev");

        let ack = run_action(
            &ctx,
            &backend,
            &ActionParams {
                action: normalize_action("ack").unwrap().into(),
                incident_id: "Q2ACCT".into(),
                ..Default::default()
            },
            "cli",
        );
        assert_eq!(ack["ok"], true);
        assert_eq!(
            captured_from.lock().unwrap().as_deref(),
            Some("james@vitruviansoftware.dev")
        );
    }
}
