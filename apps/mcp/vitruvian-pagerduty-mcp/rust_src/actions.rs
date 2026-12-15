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

//! The typed surface the dashboard, the sidecar and the Atrium extension
//! read: `doctor`, `snapshot` and incident `action`s, built on the official
//! remote tools. Tool arguments are adapted to each tool's published input
//! schema (flat, or wrapped in a single model object such as `query_model`).

use crate::audit;
use crate::auth;
use crate::cache;
use crate::config::{self, Config, Credentials, Paths};
use crate::remote_mcp::{self, Backend, McpError, RemoteMcp, ToolInfo};
use crate::rest_backend::RestBackend;
use crate::runbooks::{self, MatchInput, Runbook};
use crate::util;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// Everything a command needs.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub paths: Paths,
    pub cfg: Config,
    pub cwd: PathBuf,
}

impl Ctx {
    pub fn load() -> Self {
        let paths = Paths::resolve();
        let cfg = Config::load(&paths);
        Self {
            paths,
            cfg,
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        }
    }

    /// Reload `config.json` from disk when present so long-running servers
    /// (`pdctl mcp`, `pdctl dashboard`) pick up `pdctl settings` changes
    /// without a restart. Preserves in-memory `endpoint` / `api_base`
    /// overrides when `config.json` does not set them (used by tests).
    pub fn reloaded(&self) -> Self {
        if !self.paths.config_file().is_file() {
            return self.clone();
        }
        let mut cfg = Config::load(&self.paths);
        if cfg.endpoint.is_none() {
            cfg.endpoint = self.cfg.endpoint.clone();
        }
        if cfg.api_base.is_none() {
            cfg.api_base = self.cfg.api_base.clone();
        }
        Self {
            paths: self.paths.clone(),
            cfg,
            cwd: self.cwd.clone(),
        }
    }

    pub fn runbooks(&self) -> Vec<Runbook> {
        runbooks::load(&self.cfg, &self.paths, &self.cwd)
    }

    pub fn runbook_dirs(&self) -> Vec<String> {
        runbooks::dirs(&self.cfg, &self.paths, &self.cwd)
            .into_iter()
            .map(|(p, _)| p.display().to_string())
            .collect()
    }

    /// A client with resolved credentials.
    ///
    /// User API Tokens talk to PagerDuty's REST API v2 directly (unless an
    /// explicit `--endpoint` override is configured for testing or a custom
    /// MCP proxy), because `mcp.pagerduty.com` only accepts OAuth 2.1 tokens.
    pub fn connect(&self) -> Result<Arc<dyn Backend>, McpError> {
        let auth = auth::resolve(&self.paths, &self.cfg).map_err(McpError::Refused)?;
        let Some(auth) = auth else {
            return Err(McpError::NotConfigured);
        };
        if auth.mode == "token" && self.cfg.endpoint.is_none() {
            return Ok(Arc::new(
                RestBackend::new(&self.cfg.api_base(), auth.header)?
                    .with_from_email(self.cfg.from_email.clone()),
            ));
        }
        Ok(Arc::new(RemoteMcp::new(
            &self.cfg.endpoint(),
            &self.cfg.api_base(),
            Some(auth.header),
        )?))
    }
}

// ---------------------------------------------------------------------------
// Schema-driven argument adaptation

fn resolve_ref<'a>(root: &'a Value, schema: &'a Value) -> &'a Value {
    let mut cur = schema;
    for _ in 0..8 {
        if let Some(r) = cur.get("$ref").and_then(Value::as_str) {
            let path = r.trim_start_matches("#/");
            let mut target = root;
            for seg in path.split('/') {
                match target.get(seg) {
                    Some(t) => target = t,
                    None => return cur,
                }
            }
            cur = target;
            continue;
        }
        // Optional[Model] => anyOf [Model, null]
        if let Some(any) = cur
            .get("anyOf")
            .or_else(|| cur.get("oneOf"))
            .and_then(Value::as_array)
        {
            if let Some(non_null) = any
                .iter()
                .find(|s| s.get("type").and_then(Value::as_str) != Some("null"))
            {
                cur = non_null;
                continue;
            }
        }
        if let Some(all) = cur.get("allOf").and_then(Value::as_array) {
            if all.len() == 1 {
                cur = &all[0];
                continue;
            }
        }
        break;
    }
    cur
}

fn props(schema: &Value) -> Option<&Map<String, Value>> {
    schema.get("properties").and_then(Value::as_object)
}

fn filter_to(args: &Map<String, Value>, allowed: &Map<String, Value>) -> Map<String, Value> {
    args.iter()
        .filter(|(k, _)| allowed.contains_key(*k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// Shape `args` (a superset of plausible field names) for `tool`'s schema.
pub fn adapt_args(tool: &ToolInfo, args: Map<String, Value>) -> Value {
    let root = tool.input_schema();
    let top = resolve_ref(&root, &root);
    let Some(top_props) = props(top) else {
        return Value::Object(args);
    };
    if top_props.is_empty() {
        return json!({});
    }
    let mut out = filter_to(&args, top_props);
    let rest: Map<String, Value> = args
        .into_iter()
        .filter(|(k, _)| !top_props.contains_key(k))
        .collect();
    if rest.is_empty() {
        return Value::Object(out);
    }
    let wrappers: Vec<(&String, &Value)> = top_props
        .iter()
        .filter(|(_, s)| {
            let r = resolve_ref(&root, s);
            r.get("properties").is_some() || r.get("type").and_then(Value::as_str) == Some("object")
        })
        .collect();
    if wrappers.len() == 1 {
        let (name, s) = wrappers[0];
        if !out.contains_key(name) {
            let inner = resolve_ref(&root, s);
            let inner_args = match props(inner) {
                Some(p) => filter_to(&rest, p),
                None => rest,
            };
            if !inner_args.is_empty() || out.is_empty() {
                out.insert(name.clone(), Value::Object(inner_args));
            }
        }
        return Value::Object(out);
    }
    if !out.is_empty() {
        return Value::Object(out);
    }
    Value::Object(rest)
}

fn find_tool<'a>(tools: &'a [ToolInfo], names: &[&str]) -> Option<&'a ToolInfo> {
    names
        .iter()
        .find_map(|n| tools.iter().find(|t| t.name == *n))
}

fn snooze_tool(tools: &[ToolInfo]) -> Option<&ToolInfo> {
    tools
        .iter()
        .find(|t| t.name.to_ascii_lowercase().contains("snooze"))
}

fn args(pairs: Value) -> Map<String, Value> {
    pairs.as_object().cloned().unwrap_or_default()
}

/// Call a tool and return its payload; tool-level errors become `Err`.
pub fn call_payload(
    backend: &dyn Backend,
    tool: &ToolInfo,
    a: Map<String, Value>,
) -> Result<Value, McpError> {
    let r = backend.call(&tool.name, adapt_args(tool, a))?;
    let payload = remote_mcp::result_payload(&r);
    if remote_mcp::result_is_error(&r) {
        let msg = match &payload {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        return Err(McpError::Rpc {
            code: 0,
            message: msg.chars().take(500).collect(),
        });
    }
    Ok(payload)
}

/// The list inside a list-tool payload.
pub fn extract_list(v: &Value, keys: &[&str]) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        Value::Object(m) => {
            for k in keys
                .iter()
                .chain(["response", "items", "data", "results"].iter())
            {
                if let Some(Value::Array(a)) = m.get(*k) {
                    return a.clone();
                }
            }
            m.values()
                .find_map(|v| v.as_array().cloned())
                .unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

fn s(v: &Value, k: &str) -> Value {
    match v.get(k) {
        Some(Value::String(x)) if !x.is_empty() => Value::String(x.clone()),
        _ => Value::Null,
    }
}

fn ref_name(v: Option<&Value>) -> Option<String> {
    let v = v?;
    if let Some(x) = v.as_str() {
        return Some(x.to_string());
    }
    util::str_field(v, "name")
        .or_else(|| util::str_field(v, "summary"))
        .map(str::to_string)
}

fn ref_obj(v: Option<&Value>) -> Value {
    match v {
        Some(Value::Object(_)) => {
            let v = v.unwrap();
            json!({"id": s(v, "id"), "name": ref_name(Some(v))})
        }
        Some(Value::String(x)) => json!({"id": Value::Null, "name": x}),
        _ => Value::Null,
    }
}

/// The current user from `get_user_data`.
pub fn normalize_user(v: &Value) -> Value {
    let u = v.get("user").unwrap_or(v);
    if !u.is_object() {
        return Value::Null;
    }
    if util::str_field(u, "id").is_none()
        && ref_name(Some(u)).is_none()
        && util::str_field(u, "email").is_none()
    {
        return Value::Null;
    }
    json!({
        "id": s(u, "id"),
        "name": ref_name(Some(u)),
        "email": s(u, "email"),
    })
}

/// One incident in the shared snapshot shape.
pub fn normalize_incident(v: &Value, me: Option<&str>, rbs: &[Runbook]) -> Value {
    let service = ref_obj(v.get("service"));
    let assigned: Vec<Value> = v
        .get("assignments")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.get("assignee"))
                .map(|x| json!({"id": s(x, "id"), "name": ref_name(Some(x))}))
                .collect()
        })
        .unwrap_or_default();
    let assigned_to_me = me.is_some_and(|me| {
        assigned
            .iter()
            .any(|a| a.get("id").and_then(Value::as_str) == Some(me))
    });
    let title = v
        .get("title")
        .or_else(|| v.get("summary"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut texts = Vec::new();
    for k in ["description", "summary"] {
        if let Some(t) = v.get(k).and_then(Value::as_str) {
            texts.push(t.to_string());
        }
    }
    if let Some(b) = v.get("body") {
        texts.push(b.to_string());
    }
    if let Some(a) = v.get("alerts") {
        texts.push(a.to_string());
    }
    let input = MatchInput {
        title: title.clone(),
        service_id: service
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        service_name: service
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        texts,
        runbook_url: runbooks::find_runbook_url(v),
    };
    let m = runbooks::match_runbook(rbs, &input);
    let snoozed_until = v
        .get("pending_actions")
        .and_then(Value::as_array)
        .and_then(|a| {
            a.iter()
                .find(|p| p.get("type").and_then(Value::as_str) == Some("unacknowledge"))
        })
        .and_then(|p| p.get("at").cloned())
        .unwrap_or(Value::Null);
    let priority = v
        .get("priority")
        .and_then(|p| ref_name(Some(p)))
        .map(Value::String)
        .unwrap_or(Value::Null);
    let number = v.get("incident_number").cloned().unwrap_or(Value::Null);
    json!({
        "id": s(v, "id"),
        "incident_number": number,
        "number": number,
        "title": title,
        "status": s(v, "status"),
        "urgency": s(v, "urgency"),
        "priority": priority,
        "service": service,
        "html_url": s(v, "html_url"),
        "created_at": s(v, "created_at"),
        "updated_at": v.get("updated_at").or_else(|| v.get("last_status_change_at")).cloned().unwrap_or(Value::Null),
        "assigned_to": assigned,
        "assigned_to_me": assigned_to_me,
        "escalation_policy": ref_obj(v.get("escalation_policy")),
        "escalation_level": v.get("escalation_level").or_else(|| v.get("current_escalation_level")).cloned().unwrap_or(Value::Null),
        "matched_runbook": m.as_ref().map(|m| m.runbook.match_json()).unwrap_or(Value::Null),
        "autonomy_mode": runbooks::autonomy_mode(m.as_ref().map(|m| &m.runbook)),
        "snoozed_until": snoozed_until,
    })
}

pub fn normalize_service(v: &Value, incidents: &[Value]) -> Value {
    let id = s(v, "id");
    let open = incidents
        .iter()
        .filter(|i| i["service"]["id"] == id && !id.is_null())
        .count();
    json!({
        "id": id,
        "name": ref_name(Some(v)),
        "status": s(v, "status"),
        "open_incidents": open,
        "html_url": s(v, "html_url"),
    })
}

pub fn normalize_oncall(v: &Value, me: Option<&str>) -> Value {
    let user = v.get("user");
    let user_id = user.map(|u| s(u, "id")).unwrap_or(Value::Null);
    let sched = v.get("schedule").filter(|x| !x.is_null());
    json!({
        "schedule_id": sched.map(|x| s(x, "id")).unwrap_or(Value::Null),
        "schedule_name": sched.and_then(|x| ref_name(Some(x))),
        "user_name": ref_name(user),
        "user_id": user_id,
        "escalation_policy": ref_name(v.get("escalation_policy")),
        "level": v.get("escalation_level").cloned().unwrap_or(Value::Null),
        "start": v.get("start").cloned().unwrap_or(Value::Null),
        "end": v.get("end").cloned().unwrap_or(Value::Null),
        "is_me": me.is_some() && user_id.as_str() == me,
    })
}

fn tool_args_with_action(t: &ToolInfo, action: &str, inner: Value) -> Map<String, Value> {
    let mut a = args(inner);
    let schema = t.input_schema();
    if let Some(p) = props(&schema) {
        if p.contains_key("action") && !a.contains_key("action") {
            a.insert("action".to_string(), json!(action));
        }
    }
    a
}

/// Build a fresh snapshot from the remote tools. Partial failures are listed
/// in `errors` rather than failing the whole snapshot.
pub fn build_snapshot(backend: &dyn Backend, ctx: &Ctx) -> Result<Value, McpError> {
    let tools = backend.tools()?;
    let rbs = ctx.runbooks();
    let mut errors: Vec<String> = Vec::new();

    let user = match find_tool(&tools, &["get_user_data", "get_current_user"]) {
        Some(t) => match call_payload(backend, t, Map::new()) {
            Ok(v) => normalize_user(&v),
            Err(e) => {
                errors.push(format!("{}: {e}", t.name));
                Value::Null
            }
        },
        None => Value::Null,
    };
    let me = user.get("id").and_then(Value::as_str).map(str::to_string);

    let mut incidents: Vec<Value> = Vec::new();
    match find_tool(&tools, &["list_incidents", "browse_incidents"]) {
        Some(t) => {
            let a = tool_args_with_action(
                t,
                "list",
                json!({
                    "status": ["triggered", "acknowledged"],
                    "statuses": ["triggered", "acknowledged"],
                    "request_scope": "all",
                    "limit": 100,
                }),
            );
            match call_payload(backend, t, a) {
                Ok(v) => {
                    incidents = extract_list(&v, &["incidents"])
                        .iter()
                        .map(|i| normalize_incident(i, me.as_deref(), &rbs))
                        .filter(|i| {
                            matches!(
                                i["status"].as_str(),
                                Some("triggered") | Some("acknowledged")
                            )
                        })
                        .collect();
                }
                Err(e) => {
                    if matches!(e, McpError::Unauthorized(_) | McpError::NotConfigured) {
                        return Err(e);
                    }
                    errors.push(format!("{}: {e}", t.name));
                }
            }
        }
        None => errors.push("the remote server offers no list_incidents tool".to_string()),
    }

    let mut services: Vec<Value> = Vec::new();
    if let Some(t) = find_tool(&tools, &["list_services", "browse_services"]) {
        let a = tool_args_with_action(t, "list", json!({"limit": 100}));
        match call_payload(backend, t, a) {
            Ok(v) => {
                services = extract_list(&v, &["services"])
                    .iter()
                    .map(|x| normalize_service(x, &incidents))
                    .collect()
            }
            Err(e) => errors.push(format!("{}: {e}", t.name)),
        }
    }

    let mut oncalls: Vec<Value> = Vec::new();
    if let Some(t) = find_tool(&tools, &["list_oncalls", "browse_schedules"]) {
        let a = tool_args_with_action(t, "list_oncalls", json!({"limit": 100, "earliest": true}));
        match call_payload(backend, t, a) {
            Ok(v) => {
                oncalls = extract_list(&v, &["oncalls"])
                    .iter()
                    .map(|x| normalize_oncall(x, me.as_deref()))
                    .collect()
            }
            Err(e) => errors.push(format!("{}: {e}", t.name)),
        }
    }

    Ok(json!({
        "schema": 1,
        "fetched_at": util::now_rfc3339(),
        "stale": false,
        "configured": true,
        "region": ctx.cfg.region,
        "poll_seconds": ctx.cfg.poll_seconds,
        "poll_interval_secs": ctx.cfg.poll_seconds,
        "user": user,
        "incidents": incidents,
        "services": services,
        "oncalls": oncalls,
        "runbooks_count": rbs.len(),
        "errors": errors,
    }))
}

/// The snapshot, from `cache.json` when fresh. Unconfigured: an empty
/// snapshot with `configured: false` (never an error, so UIs can render
/// setup guidance).
pub fn snapshot(ctx: &Ctx, force: bool) -> Result<Value, String> {
    let creds = Credentials::load(&ctx.paths);
    if !creds.is_configured() {
        return Ok(json!({
            "schema": 1,
            "fetched_at": util::now_rfc3339(),
            "stale": false,
            "configured": false,
            "region": ctx.cfg.region,
            "poll_seconds": ctx.cfg.poll_seconds,
            "poll_interval_secs": ctx.cfg.poll_seconds,
            "user": Value::Null,
            "incidents": [],
            "services": [],
            "oncalls": [],
            "runbooks_count": ctx.runbooks().len(),
            "errors": [format!("PagerDuty is not set up: run `{}`", config::SETUP_COMMAND)],
            "setup_command": config::SETUP_COMMAND,
        }));
    }
    cache::get_or_refresh(&ctx.paths, cache::TTL_SECS, force, || {
        let client = ctx.connect().map_err(|e| e.to_string())?;
        build_snapshot(&*client, ctx).map_err(|e| e.to_string())
    })
}

/// `doctor --json` / `/api/setup`.
pub fn doctor(ctx: &Ctx, probe: bool) -> Value {
    let creds = Credentials::load(&ctx.paths);
    let configured = creds.is_configured();
    let mut checks = vec![json!({
        "name": "credentials",
        "ok": configured,
        "detail": match creds.auth_mode() {
            Some("token") => "User API Token".to_string(),
            Some(_) => "OAuth (pdctl login)".to_string(),
            None => format!("not set up: run `{}` (or `pdctl login`)", config::SETUP_COMMAND),
        }
    })];
    let mut authenticated = false;
    let mut reachable = false;
    let mut user = Value::Null;
    let mut tools_count = Value::Null;
    let uses_rest = creds.auth_mode() == Some("token") && ctx.cfg.endpoint.is_none();
    let active_endpoint = if uses_rest {
        ctx.cfg.api_base()
    } else {
        ctx.cfg.endpoint()
    };
    if configured && probe {
        match ctx.connect() {
            Ok(client) => match client.tools() {
                Ok(tools) => {
                    reachable = true;
                    authenticated = true;
                    tools_count = json!(tools.len());
                    if let Some(t) = find_tool(&tools, &["get_user_data", "get_current_user"]) {
                        if let Ok(v) = call_payload(&*client, t, Map::new()) {
                            user = normalize_user(&v);
                        }
                    }
                    let detail = if uses_rest && user.is_null() {
                        format!(
                            "{} tools via REST API v2 at {active_endpoint} (General Access key; set `pdctl settings --from-email <email>` for writes)",
                            tools.len()
                        )
                    } else if uses_rest {
                        format!("{} tools via REST API v2 at {active_endpoint}", tools.len())
                    } else {
                        format!("{} tools at {active_endpoint}", tools.len())
                    };
                    checks.push(json!({"name": "mcp", "ok": true, "detail": detail}));
                }
                Err(e) => {
                    reachable = matches!(
                        e,
                        McpError::Unauthorized(_) | McpError::Http(..) | McpError::Rpc { .. }
                    );
                    checks.push(json!({"name": "mcp", "ok": false, "detail": e.to_string()}));
                }
            },
            Err(e) => checks.push(json!({"name": "mcp", "ok": false, "detail": e.to_string()})),
        }
    }
    let audit_ok = audit::writable(&ctx.paths);
    checks.push(json!({"name": "audit_log", "ok": audit_ok, "detail": ctx.paths.audit_file().display().to_string()}));
    let rb_count = ctx.runbooks().len();
    checks.push(json!({"name": "runbooks", "ok": true, "detail": format!("{rb_count} runbooks")}));
    json!({
        "schema": 1,
        "ok": configured && (!probe || authenticated) && audit_ok,
        "version": crate::VERSION,
        "configured": configured,
        "authenticated": authenticated,
        "auth_mode": creds.auth_mode(),
        "auth": {"method": creds.auth_mode(), "ok": authenticated},
        "region": ctx.cfg.region,
        "endpoint": active_endpoint,
        "transport": if uses_rest { "rest_v2" } else { "mcp" },
        "user": user,
        "mcp_reachable": reachable,
        "remote_tools": tools_count,
        "runbook_dirs": ctx.runbook_dirs(),
        "runbooks_count": rb_count,
        "poll_seconds": ctx.cfg.poll_seconds,
        "poll_interval_secs": ctx.cfg.poll_seconds,
        "config_dir": ctx.paths.home.display().to_string(),
        "capabilities": {"watcher": false, "send_message": false},
        "setup_command": if configured { Value::Null } else { Value::String(config::SETUP_COMMAND.to_string()) },
        "checks": checks,
    })
}

// ---------------------------------------------------------------------------
// Actions

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ActionParams {
    pub action: String,
    pub incident_id: String,
    pub minutes: Option<u64>,
    pub note: Option<String>,
    pub level: Option<u64>,
    pub user_id: Option<String>,
}

pub const ACTIONS: [&str; 6] = ["ack", "resolve", "snooze", "note", "escalate", "reassign"];

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn normalize_action(a: &str) -> Option<&'static str> {
    match a.trim().to_ascii_lowercase().as_str() {
        "ack" | "acknowledge" => Some("ack"),
        "resolve" => Some("resolve"),
        "snooze" => Some("snooze"),
        "note" | "add_note" => Some("note"),
        "escalate" => Some("escalate"),
        "reassign" | "assign" => Some("reassign"),
        _ => None,
    }
}

impl ActionParams {
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let action = v.get("action").and_then(Value::as_str).unwrap_or("");
        let action =
            normalize_action(action).ok_or_else(|| format!("unknown action {action:?}"))?;
        let num = |k: &str| {
            v.get(k).and_then(|x| {
                x.as_u64()
                    .or_else(|| x.as_str().and_then(|s| s.trim().parse().ok()))
            })
        };
        let minutes = num("minutes").or_else(|| {
            v.get("duration")
                .and_then(Value::as_str)
                .and_then(util::parse_duration_secs)
                .map(|s| s.div_ceil(60))
        });
        Ok(Self {
            action: action.to_string(),
            incident_id: v
                .get("incident_id")
                .or_else(|| v.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            minutes,
            note: v.get("note").and_then(Value::as_str).map(str::to_string),
            level: num("level"),
            user_id: v.get("user_id").and_then(Value::as_str).map(str::to_string),
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        if !ACTIONS.contains(&self.action.as_str()) {
            return Err(format!("unknown action {:?}", self.action));
        }
        if !valid_id(&self.incident_id) {
            return Err(format!("invalid incident id {:?}", self.incident_id));
        }
        match self.action.as_str() {
            "snooze" => {
                let m = self.minutes.unwrap_or(60);
                if m == 0 || m > 7 * 24 * 60 {
                    return Err("snooze minutes must be between 1 and 10080".to_string());
                }
            }
            "note" => {
                let n = self.note.as_deref().unwrap_or("").trim();
                if n.is_empty() {
                    return Err("note text is required (--note)".to_string());
                }
                if n.len() > 25_000 {
                    return Err("note is too long".to_string());
                }
            }
            "reassign" => {
                if !self.user_id.as_deref().is_some_and(valid_id) {
                    return Err("a valid --user-id is required to reassign".to_string());
                }
            }
            "escalate" => {
                if let Some(l) = self.level {
                    if l == 0 || l > 20 {
                        return Err("escalation level must be between 1 and 20".to_string());
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn manage_args(tool: &ToolInfo, id: &str, extra: Value) -> Map<String, Value> {
    let mut a = args(json!({"incident_ids": [id]}));
    if tool.input_schema().to_string().contains("\"action\"") {
        a.insert("action".to_string(), json!("update"));
    }
    if let Some(m) = extra.as_object() {
        for (k, v) in m {
            a.insert(k.clone(), v.clone());
        }
    }
    a
}

fn run_remote(backend: &dyn Backend, p: &ActionParams) -> Result<Value, McpError> {
    let tools = backend.tools()?;
    let manage = || {
        find_tool(&tools, &["manage_incidents"]).ok_or_else(|| {
            McpError::Protocol("the remote server offers no manage_incidents tool".to_string())
        })
    };
    let id = p.incident_id.as_str();
    match p.action.as_str() {
        "ack" => {
            let t = manage()?;
            call_payload(
                backend,
                t,
                manage_args(t, id, json!({"status": "acknowledged"})),
            )
        }
        "resolve" => {
            let t = manage()?;
            call_payload(
                backend,
                t,
                manage_args(t, id, json!({"status": "resolved"})),
            )
        }
        "escalate" => {
            let t = manage()?;
            let level = p.level.unwrap_or(2);
            call_payload(
                backend,
                t,
                manage_args(t, id, json!({"escalation_level": level})),
            )
        }
        "reassign" => {
            let t = manage()?;
            let uid = p.user_id.clone().unwrap_or_default();
            let schema = t.input_schema().to_string();
            let field = if schema.contains("\"assignement\"") {
                "assignement"
            } else {
                "assignment"
            };
            let value = if schema.contains("\"user_ids\"") {
                json!({"user_ids": [uid]})
            } else {
                json!({"assignee": {"id": uid, "type": "user_reference"}})
            };
            let mut extra = Map::new();
            extra.insert(field.to_string(), value);
            call_payload(backend, t, manage_args(t, id, Value::Object(extra)))
        }
        "note" => {
            let note = p.note.clone().unwrap_or_default();
            if let Some(t) = find_tool(
                &tools,
                &[
                    "add_note_to_incident",
                    "create_incident_note",
                    "add_incident_note",
                ],
            ) {
                call_payload(
                    backend,
                    t,
                    args(json!({"incident_id": id, "note": note, "content": note})),
                )
            } else if let Some(t) = find_tool(&tools, &["manage_incidents"])
                .filter(|t| t.input_schema().to_string().contains("\"action\""))
            {
                let mut a = args(json!({
                    "incident_ids": [id],
                    "incident_id": id,
                    "note": note,
                    "content": note,
                }));
                a.insert("action".to_string(), json!("add_note"));
                call_payload(backend, t, a)
            } else {
                return Err(McpError::Protocol(
                    "the remote server offers no note tool".to_string(),
                ));
            }
        }
        "snooze" => {
            let secs = p.minutes.unwrap_or(60) * 60;
            match snooze_tool(&tools) {
                Some(t) => call_payload(
                    backend,
                    t,
                    args(json!({"incident_id": id, "duration": secs, "duration_seconds": secs})),
                ),
                None => backend.rest_snooze(id, secs),
            }
        }
        other => Err(McpError::Refused(format!("unknown action {other}"))),
    }
}

/// Run an incident action through the audit log (fail-closed) and drop the
/// cache afterwards. Returns the `{ok, incident_id, action, result}` shape.
pub fn run_action(ctx: &Ctx, backend: &dyn Backend, p: &ActionParams, source: &str) -> Value {
    if let Err(e) = p.validate() {
        return json!({"ok": false, "incident_id": p.incident_id, "action": p.action, "error": e, "result": Value::Null});
    }
    let audit_args = json!({
        "minutes": p.minutes,
        "level": p.level,
        "user_id": p.user_id,
        "note_chars": p.note.as_ref().map(|n| n.chars().count()),
    });
    let intent = match audit::intent(
        &ctx.paths,
        source,
        &p.action,
        Some(&p.incident_id),
        &audit_args,
    ) {
        Ok(i) => i,
        Err(e) => {
            return json!({"ok": false, "incident_id": p.incident_id, "action": p.action, "error": e, "result": Value::Null})
        }
    };
    let res = run_remote(backend, p);
    cache::invalidate(&ctx.paths);
    match res {
        Ok(v) => {
            let audit_err = audit::outcome(
                &ctx.paths,
                &intent,
                source,
                &p.action,
                Some(&p.incident_id),
                true,
                "ok",
            )
            .err();
            let mut out = json!({"ok": true, "incident_id": p.incident_id, "action": p.action, "result": v, "message": format!("{} done for {}", p.action, p.incident_id)});
            if let Some(e) = audit_err {
                out["audit_warning"] = Value::String(e);
            }
            out
        }
        Err(e) => {
            let msg = e.to_string();
            let _ = audit::outcome(
                &ctx.paths,
                &intent,
                source,
                &p.action,
                Some(&p.incident_id),
                false,
                &msg,
            );
            json!({"ok": false, "incident_id": p.incident_id, "action": p.action, "error": msg, "error_code": e.code(), "result": Value::Null})
        }
    }
}

/// Connect and run an action (the CLI, dashboard and sidecar path).
pub fn action(ctx: &Ctx, p: &ActionParams, source: &str) -> Value {
    if let Err(e) = p.validate() {
        return json!({"ok": false, "incident_id": p.incident_id, "action": p.action, "error": e, "result": Value::Null});
    }
    match ctx.connect() {
        Ok(client) => run_action(ctx, &*client, p, source),
        Err(e) => {
            json!({"ok": false, "incident_id": p.incident_id, "action": p.action, "error": e.to_string(), "error_code": e.code(), "result": Value::Null})
        }
    }
}

/// Match an incident (fetched by id through `get_incident`) to a runbook.
pub fn match_for_incident(
    ctx: &Ctx,
    backend: &dyn Backend,
    incident_id: &str,
) -> Result<Value, McpError> {
    let tools = backend.tools()?;
    let t = find_tool(&tools, &["get_incident", "browse_incidents"]).ok_or_else(|| {
        McpError::Protocol("the remote server offers no get_incident tool".to_string())
    })?;
    let v = call_payload(
        backend,
        t,
        tool_args_with_action(
            t,
            "get",
            json!({"incident_id": incident_id, "id": incident_id}),
        ),
    )?;
    let inc = v.get("incident").unwrap_or(&v).clone();
    let mut texts = Vec::new();
    if let Some(at) = find_tool(
        &tools,
        &["list_alerts_from_incident", "list_incident_alerts"],
    ) {
        if let Ok(alerts) = call_payload(backend, at, args(json!({"incident_id": incident_id}))) {
            texts.push(alerts.to_string());
        }
    }
    let mut merged = inc.clone();
    if !texts.is_empty() {
        merged["alerts"] = Value::String(texts.join("\n"));
    }
    let norm = normalize_incident(&merged, None, &ctx.runbooks());
    Ok(json!({
        "incident_id": incident_id,
        "matched_runbook": norm["matched_runbook"],
        "autonomy_mode": norm["autonomy_mode"],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote_mcp::mock;
    use crate::util::testutil::temp_dir;

    fn ctx_for(server: &mock::Server, name: &str) -> Ctx {
        let dir = temp_dir(name);
        let paths = Paths::at(dir.join("home"));
        let cfg = Config {
            endpoint: Some(format!("{}/mcp", server.url)),
            api_base: Some(format!("{}/rest", server.url)),
            ..Config::default()
        };
        cfg.save(&paths).unwrap();
        Credentials {
            api_token: Some(mock::TOKEN.to_string()),
            oauth: None,
        }
        .save(&paths)
        .unwrap();
        let cwd = dir.join("repo");
        std::fs::create_dir_all(cwd.join("docs/runbooks")).unwrap();
        std::fs::write(
            cwd.join("docs/runbooks/cpu.md"),
            "---\nid: api-cpu\ntitle: API CPU\nservices: [api-gateway]\nalert_patterns: [High CPU]\n---\nScale up.\n",
        )
        .unwrap();
        Ctx { paths, cfg, cwd }
    }

    #[test]
    fn adapt_wraps_into_a_single_model_and_filters() {
        let t = ToolInfo::from_value(&json!({"name":"list_incidents","inputSchema":{"type":"object","properties":{"query_model":{"$ref":"#/$defs/Q"}},"$defs":{"Q":{"type":"object","properties":{"status":{},"limit":{}}}}}})).unwrap();
        let out = adapt_args(
            &t,
            args(json!({"status": ["triggered"], "statuses": ["x"], "limit": 5})),
        );
        assert_eq!(
            out,
            json!({"query_model": {"status": ["triggered"], "limit": 5}})
        );
        let flat = ToolInfo::from_value(&json!({"name":"add_note_to_incident","inputSchema":{"type":"object","properties":{"incident_id":{},"note":{}}}})).unwrap();
        let out = adapt_args(
            &flat,
            args(json!({"incident_id": "P1", "note": "n", "content": "n"})),
        );
        assert_eq!(out, json!({"incident_id": "P1", "note": "n"}));
        let none = ToolInfo::from_value(
            &json!({"name":"get_user_data","inputSchema":{"type":"object","properties":{}}}),
        )
        .unwrap();
        assert_eq!(adapt_args(&none, Map::new()), json!({}));
    }

    #[test]
    fn snapshot_against_mock_remote_mcp_matches_contract() {
        let server = mock::pagerduty(mock::PdOptions {
            sse: true,
            snooze_tool: false,
        });
        let ctx = ctx_for(&server, "snap");
        let snap = snapshot(&ctx, false).unwrap();
        assert_eq!(snap["stale"], false);
        assert_eq!(snap["user"]["name"], "Pat Oncall");
        let incs = snap["incidents"].as_array().unwrap();
        assert_eq!(incs.len(), 2);
        let p1 = &incs[0];
        for key in [
            "id",
            "incident_number",
            "title",
            "status",
            "urgency",
            "service",
            "html_url",
            "created_at",
            "updated_at",
            "assigned_to",
            "escalation_policy",
            "matched_runbook",
            "autonomy_mode",
        ] {
            assert!(p1.get(key).is_some(), "missing {key}");
        }
        assert_eq!(p1["service"]["name"], "api-gateway");
        assert_eq!(p1["priority"], "P1");
        assert_eq!(p1["matched_runbook"]["id"], "api-cpu");
        assert_eq!(p1["matched_runbook"]["autonomy"], "auto");
        assert_eq!(p1["autonomy_mode"], "autonomous");
        assert_eq!(p1["assigned_to_me"], true);
        assert_eq!(incs[1]["matched_runbook"], Value::Null);
        assert_eq!(incs[1]["autonomy_mode"], "human_in_the_loop");
        let svcs = snap["services"].as_array().unwrap();
        assert_eq!(svcs[0]["open_incidents"], 1);
        let oc = snap["oncalls"].as_array().unwrap();
        assert_eq!(oc[0]["is_me"], true);
        assert_eq!(oc[0]["schedule_name"], "Primary rotation");
        assert_eq!(oc[1]["is_me"], false);
        assert_eq!(snap["runbooks_count"], 1);
        // list_incidents was wrapped in query_model.
        let reqs = server.requests.lock().unwrap();
        let li = reqs
            .iter()
            .map(|r| r.json())
            .find(|j| j["params"]["name"] == "list_incidents")
            .unwrap();
        assert_eq!(
            li["params"]["arguments"]["query_model"]["request_scope"],
            "all"
        );
        assert!(li["params"]["arguments"]["query_model"]
            .get("statuses")
            .is_none());
        drop(reqs);
        // Served from cache.json on the second call.
        let n = server.requests.lock().unwrap().len();
        snapshot(&ctx, false).unwrap();
        assert_eq!(server.requests.lock().unwrap().len(), n);
    }

    #[test]
    fn unconfigured_snapshot_and_doctor_give_guidance() {
        let dir = temp_dir("unconf");
        let ctx = Ctx {
            paths: Paths::at(dir.join("home")),
            cfg: Config::default(),
            cwd: dir.clone(),
        };
        if std::env::var("PAGERDUTY_USER_API_TOKEN").is_ok()
            || std::env::var("PAGERDUTY_API_TOKEN").is_ok()
        {
            return;
        }
        let snap = snapshot(&ctx, false).unwrap();
        assert_eq!(snap["configured"], false);
        assert_eq!(snap["incidents"], json!([]));
        let d = doctor(&ctx, true);
        assert_eq!(d["configured"], false);
        assert_eq!(d["authenticated"], false);
        assert_eq!(d["ok"], false);
        assert_eq!(d["capabilities"]["watcher"], false);
        assert!(d["setup_command"].as_str().unwrap().contains("pdctl setup"));
    }

    #[test]
    fn doctor_probes_the_mock() {
        let server = mock::pagerduty(mock::PdOptions {
            sse: false,
            snooze_tool: false,
        });
        let ctx = ctx_for(&server, "doctor");
        let d = doctor(&ctx, true);
        assert_eq!(d["authenticated"], true);
        assert_eq!(d["mcp_reachable"], true);
        assert_eq!(d["auth_mode"], "token");
        assert_eq!(d["user"]["id"], "PME");
        assert_eq!(d["ok"], true);
        assert!(!d.to_string().contains(mock::TOKEN));
    }

    #[test]
    fn actions_are_audited_and_shaped_for_the_tool() {
        let server = mock::pagerduty(mock::PdOptions {
            sse: false,
            snooze_tool: false,
        });
        let ctx = ctx_for(&server, "actions");
        cache::write(&ctx.paths, &json!({"x": 1})).unwrap();
        let r = action(
            &ctx,
            &ActionParams {
                action: "ack".into(),
                incident_id: "P1".into(),
                ..Default::default()
            },
            "cli",
        );
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["incident_id"], "P1");
        assert!(
            cache::read_fresh(&ctx.paths, 25).is_none(),
            "cache invalidated"
        );
        let r = action(
            &ctx,
            &ActionParams {
                action: "reassign".into(),
                incident_id: "P1".into(),
                user_id: Some("PU2".into()),
                ..Default::default()
            },
            "cli",
        );
        assert_eq!(r["ok"], true);
        let r = action(
            &ctx,
            &ActionParams {
                action: "note".into(),
                incident_id: "P1".into(),
                note: Some("Scaled up".into()),
                ..Default::default()
            },
            "cli",
        );
        assert_eq!(r["ok"], true);
        // No snooze tool: REST fallback.
        let r = action(
            &ctx,
            &ActionParams {
                action: "snooze".into(),
                incident_id: "P1".into(),
                minutes: Some(60),
                ..Default::default()
            },
            "cli",
        );
        assert_eq!(r["ok"], true, "{r}");
        let reqs = server.requests.lock().unwrap();
        let calls: Vec<Value> = reqs
            .iter()
            .map(|r| r.json())
            .filter(|j| j["method"] == "tools/call")
            .collect();
        assert_eq!(
            calls[0]["params"]["arguments"],
            json!({"manage_request": {"incident_ids": ["P1"], "status": "acknowledged"}})
        );
        assert_eq!(
            calls[1]["params"]["arguments"]["manage_request"]["assignement"],
            json!({"user_ids": ["PU2"]})
        );
        assert_eq!(
            calls[2]["params"]["arguments"],
            json!({"incident_id": "P1", "note": "Scaled up"})
        );
        assert!(reqs.iter().any(|r| r.path == "/rest/incidents/P1/snooze"));
        drop(reqs);
        let entries = audit::tail(&ctx.paths, 100);
        assert_eq!(entries.len(), 8);
        assert!(entries.iter().all(|e| !e.to_string().contains(mock::TOKEN)));
        // Validation never reaches the network or the log.
        let r = action(
            &ctx,
            &ActionParams {
                action: "ack".into(),
                incident_id: "../x".into(),
                ..Default::default()
            },
            "cli",
        );
        assert_eq!(r["ok"], false);
        assert_eq!(audit::tail(&ctx.paths, 100).len(), 8);
    }

    #[test]
    fn snooze_uses_the_remote_tool_when_offered() {
        let server = mock::pagerduty(mock::PdOptions {
            sse: false,
            snooze_tool: true,
        });
        let ctx = ctx_for(&server, "snooze-tool");
        let r = action(
            &ctx,
            &ActionParams {
                action: "snooze".into(),
                incident_id: "P1".into(),
                minutes: Some(15),
                ..Default::default()
            },
            "cli",
        );
        assert_eq!(r["ok"], true);
        let reqs = server.requests.lock().unwrap();
        assert!(!reqs.iter().any(|r| r.path.contains("/rest/")));
        let call = reqs
            .iter()
            .map(|r| r.json())
            .find(|j| j["params"]["name"] == "snooze_incident")
            .unwrap();
        assert_eq!(
            call["params"]["arguments"],
            json!({"incident_id": "P1", "duration": 900})
        );
    }

    #[test]
    fn writes_refuse_when_the_audit_log_is_unwritable() {
        let server = mock::pagerduty(mock::PdOptions {
            sse: false,
            snooze_tool: false,
        });
        let ctx = ctx_for(&server, "closed");
        std::fs::create_dir_all(ctx.paths.audit_file()).unwrap();
        let r = action(
            &ctx,
            &ActionParams {
                action: "resolve".into(),
                incident_id: "P1".into(),
                ..Default::default()
            },
            "cli",
        );
        assert_eq!(r["ok"], false);
        assert!(r["error"].as_str().unwrap().contains("audit log"));
        let reqs = server.requests.lock().unwrap();
        assert!(!reqs.iter().any(|r| r.json()["method"] == "tools/call"));
    }

    #[test]
    fn action_params_from_json_accepts_aliases() {
        let p = ActionParams::from_json(&json!({"action": "acknowledge", "incident_id": "P1"}))
            .unwrap();
        assert_eq!(p.action, "ack");
        let p = ActionParams::from_json(&json!({"action": "snooze", "id": "P1", "duration": "1h"}))
            .unwrap();
        assert_eq!(p.minutes, Some(60));
        assert!(ActionParams::from_json(&json!({"action": "delete"})).is_err());
    }

    #[test]
    fn consolidated_browse_and_manage_tools_work() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(String, Value)>::new()));
        let cap = seen.clone();
        let server = mock::start(Arc::new(move |req| {
            let j = req.json();
            let method = j["method"].as_str().unwrap_or("");
            let resp = |status: u16, hdrs: Vec<(&str, &str)>, body: Value| mock::Response {
                status,
                headers: hdrs
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                body: if body.is_null() {
                    String::new()
                } else {
                    body.to_string()
                },
            };
            match method {
                "initialize" => resp(
                    200,
                    vec![
                        ("mcp-session-id", "s-cons"),
                        ("Content-Type", "application/json"),
                    ],
                    json!({"jsonrpc":"2.0","id":j["id"],"result":{"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"mock","version":"1"}}}),
                ),
                "notifications/initialized" => resp(204, vec![], Value::Null),
                "tools/list" => resp(
                    200,
                    vec![("Content-Type", "application/json")],
                    json!({"jsonrpc":"2.0","id":j["id"],"result":{"tools":[
                        {"name":"get_user_data","inputSchema":{"type":"object","properties":{}}},
                        {"name":"browse_incidents","inputSchema":{"type":"object","properties":{"action":{"type":"string"},"query_model":{"type":"object","properties":{"status":{"type":"array"},"limit":{"type":"integer"}}}}}},
                        {"name":"browse_services","inputSchema":{"type":"object","properties":{"action":{"type":"string"},"query_model":{"type":"object","properties":{"limit":{"type":"integer"}}}}}},
                        {"name":"browse_schedules","inputSchema":{"type":"object","properties":{"action":{"type":"string"},"query_model":{"type":"object","properties":{"limit":{"type":"integer"}}}}}},
                        {"name":"manage_incidents","inputSchema":{"type":"object","properties":{"action":{"type":"string"},"incident_ids":{"type":"array"},"note":{"type":"string"},"status":{"type":"string"}}}}
                    ]}}),
                ),
                "tools/call" => {
                    let name = j["params"]["name"].as_str().unwrap_or("").to_string();
                    let args = j["params"]["arguments"].clone();
                    cap.lock().unwrap().push((name.clone(), args));
                    let payload = match name.as_str() {
                        "get_user_data" => json!({"user":{"id":"U1","name":"Ada","email":"a@b.c"}}),
                        "browse_incidents" => {
                            json!({"incidents":[{"id":"P1","incident_number":1,"title":"Down","status":"triggered","urgency":"high","service":{"id":"S1","summary":"Web"}}]})
                        }
                        "browse_services" => {
                            json!({"services":[{"id":"S1","name":"Web","status":"critical"}]})
                        }
                        "browse_schedules" => json!({"oncalls":[]}),
                        _ => json!({"ok":true}),
                    };
                    resp(
                        200,
                        vec![("Content-Type", "application/json")],
                        json!({"jsonrpc":"2.0","id":j["id"],"result":{"content":[{"type":"text","text":payload.to_string()}]}}),
                    )
                }
                _ => resp(404, vec![], json!({})),
            }
        }));
        let ctx = ctx_for(&server, "consolidated");
        let snap = build_snapshot(&*ctx.connect().unwrap(), &ctx).unwrap();
        assert_eq!(snap["incidents"].as_array().unwrap().len(), 1);
        assert_eq!(snap["services"].as_array().unwrap().len(), 1);

        let r = action(
            &ctx,
            &ActionParams {
                action: "note".into(),
                incident_id: "P1".into(),
                note: Some("investigating".into()),
                ..Default::default()
            },
            "cli",
        );
        assert_eq!(r["ok"], true);
        let calls = seen.lock().unwrap();
        assert!(calls.iter().any(|(n, a)| n == "browse_incidents"
            && a["action"] == "list"
            && a["query_model"]["status"] == json!(["triggered", "acknowledged"])));
        assert!(calls.iter().any(|(n, a)| n == "manage_incidents"
            && a["action"] == "add_note"
            && a["note"] == "investigating"));
    }

    #[test]
    fn user_api_token_without_endpoint_uses_rest_backend() {
        let server = mock::start(Arc::new(|req| {
            let body = if req.path == "/users/me" {
                json!({"user":{"id":"U99","name":"Token User","email":"t@example.com"}})
            } else {
                json!({})
            };
            mock::Response {
                status: 200,
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: body.to_string(),
            }
        }));
        let dir = temp_dir("token-rest");
        let paths = Paths::at(dir.join("home"));
        paths.ensure().unwrap();
        Config {
            endpoint: None,
            api_base: Some(server.url.clone()),
            ..Config::default()
        }
        .save(&paths)
        .unwrap();
        Credentials {
            api_token: Some("pd-token-1234567890".into()),
            oauth: None,
        }
        .save(&paths)
        .unwrap();
        let ctx = Ctx {
            cfg: Config::load(&paths),
            paths,
            cwd: dir.join("cwd"),
        };
        let doc = doctor(&ctx, true);
        assert_eq!(doc["authenticated"], true);
        assert_eq!(doc["transport"], "rest_v2");
        assert_eq!(doc["user"]["id"], "U99");
    }
}
