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

//! `pdctl mcp`: the stdio JSON-RPC 2.0 MCP server agents launch. It proxies
//! PagerDuty's official remote tools (auditing every write, fail-closed, and
//! dropping `cache.json` after it) and adds local tools for setup status and
//! runbooks. Before setup it still starts and answers with guidance.

use crate::actions::{self, Ctx};
use crate::audit;
use crate::cache;
use crate::remote_mcp::{Backend, McpError, ToolInfo};
use crate::runbooks::{self, MatchInput, Writer};
use serde_json::{json, Map, Value};
use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex};

pub const SUPPORTED_PROTOCOLS: [&str; 3] = ["2024-11-05", "2025-03-26", "2025-06-18"];

pub const INSTRUCTIONS: &str = "PagerDuty incident response through PagerDuty's official MCP server plus local runbooks. \
Call get_setup_status first if anything fails. For an incident: fetch it (get_incident, alerts, notes), then call match_runbook. \
If it returns autonomy_mode=autonomous, follow the runbook end to end (acknowledge, diagnose, remediate, verify recovery, add a summary note, resolve) and escalate to the human only if remediation or verification fails. \
Otherwise stay human-in-the-loop: read-only diagnostics, propose actions and wait for approval, and once resolved draft a runbook with save_runbook (autonomy confirm). \
Every write is recorded in pdctl's audit log; never paste credentials into notes.";

pub type BackendFactory = Box<dyn Fn() -> Result<Arc<dyn Backend>, McpError> + Send + Sync>;

pub struct Server {
    ctx: Ctx,
    factory: BackendFactory,
    backend: Mutex<Option<Arc<dyn Backend>>>,
}

fn local_tool(name: &str, title: &str, description: &str, schema: Value, read_only: bool) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": schema,
        "annotations": {
            "readOnlyHint": read_only,
            "destructiveHint": false,
            "idempotentHint": read_only,
            "openWorldHint": false
        }
    })
}

pub fn local_tools() -> Vec<Value> {
    let str_list = json!({"type": "array", "items": {"type": "string"}});
    vec![
        local_tool(
            "get_setup_status",
            "PagerDuty setup status",
            "Whether pdctl is configured and authenticated, the region and endpoint, the current user, runbook folders, and how to finish setup.",
            json!({"type": "object", "properties": {}}),
            true,
        ),
        local_tool(
            "list_runbooks",
            "List runbooks",
            "Runbooks from the repo (.pagerduty/runbooks, docs/runbooks, docs/operations), configured folders and the global folder.",
            json!({"type": "object", "properties": {"query": {"type": "string", "description": "Filter by id, title, service or tag"}}}),
            true,
        ),
        local_tool(
            "get_runbook",
            "Read a runbook",
            "The full runbook (frontmatter and Markdown body) by id.",
            json!({"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}),
            true,
        ),
        local_tool(
            "match_runbook",
            "Match an incident to a runbook",
            "Find the runbook for an incident (by incident_id, or by title/service/alert text). Returns matched_runbook and autonomy_mode: autonomous when the runbook says autonomy: auto, else human_in_the_loop.",
            json!({"type": "object", "properties": {
                "incident_id": {"type": "string"},
                "title": {"type": "string"},
                "service": {"type": "string"},
                "text": {"type": "string", "description": "Alert summaries or bodies"},
                "runbook_url": {"type": "string"}
            }}),
            true,
        ),
        local_tool(
            "save_runbook",
            "Save a runbook",
            "Write a YAML-frontmatter Markdown runbook (default: the global folder; scope \"repo\" writes ./docs/runbooks). Agents save autonomy confirm; autonomy auto is refused and must be promoted by a human. Existing files need replace: true.",
            json!({"type": "object", "properties": {
                "id": {"type": "string"},
                "title": {"type": "string"},
                "services": str_list,
                "alert_patterns": str_list,
                "autonomy": {"type": "string", "enum": ["confirm", "auto"]},
                "tags": str_list,
                "body": {"type": "string", "description": "Markdown: symptoms, diagnosis, remediation, verification"},
                "scope": {"type": "string", "enum": ["global", "repo"]},
                "replace": {"type": "boolean"}
            }, "required": ["title", "body"]}),
            false,
        ),
        local_tool(
            "validate_runbook",
            "Validate a runbook",
            "Check a runbook (full file text in content, or the save_runbook fields) without writing it.",
            json!({"type": "object", "properties": {
                "content": {"type": "string"},
                "title": {"type": "string"},
                "services": str_list,
                "alert_patterns": str_list,
                "autonomy": {"type": "string"},
                "body": {"type": "string"}
            }}),
            true,
        ),
    ]
}

fn is_local(name: &str) -> bool {
    matches!(
        name,
        "get_setup_status"
            | "list_runbooks"
            | "get_runbook"
            | "match_runbook"
            | "save_runbook"
            | "validate_runbook"
    )
}

fn text_result(v: &Value, is_error: bool) -> Value {
    let mut r = json!({
        "content": [{"type": "text", "text": serde_json::to_string_pretty(v).unwrap_or_default()}],
        "isError": is_error,
    });
    if v.is_object() {
        r["structuredContent"] = v.clone();
    }
    r
}

fn error_result(msg: &str) -> Value {
    json!({"content": [{"type": "text", "text": msg}], "isError": true})
}

impl Server {
    pub fn new(ctx: Ctx) -> Self {
        let c = ctx.clone();
        Self::with_factory(ctx, Box::new(move || c.reloaded().connect()))
    }

    pub fn with_factory(ctx: Ctx, factory: BackendFactory) -> Self {
        Self {
            ctx,
            factory,
            backend: Mutex::new(None),
        }
    }

    fn backend(&self) -> Result<Arc<dyn Backend>, McpError> {
        if let Some(b) = self.backend.lock().unwrap().clone() {
            return Ok(b);
        }
        let b = (self.factory)()?;
        *self.backend.lock().unwrap() = Some(b.clone());
        Ok(b)
    }

    fn remote_tools(&self) -> Result<Vec<ToolInfo>, McpError> {
        let b = self.backend()?;
        match b.tools() {
            Ok(t) => Ok(t),
            Err(e) => {
                // Credentials may change (pdctl setup) while we run.
                *self.backend.lock().unwrap() = None;
                Err(e)
            }
        }
    }

    pub fn list_tools(&self) -> Vec<Value> {
        let mut tools = local_tools();
        if let Ok(remote) = self.remote_tools() {
            for t in remote {
                if !is_local(&t.name) {
                    tools.push(t.raw);
                }
            }
        }
        tools
    }

    fn setup_guidance(&self, err: &McpError) -> String {
        format!(
            "{err}\n\nTo connect PagerDuty, run in a terminal:\n  pdctl setup --token      (User API Token: My Profile > User Settings > Create API User Token)\n  pdctl login              (or OAuth in the browser)\n  pdctl doctor             (check)\nThe local runbook tools (list_runbooks, match_runbook, save_runbook) work without it."
        )
    }

    fn call_local(&self, name: &str, args: &Map<String, Value>) -> Value {
        let ctx = &self.ctx.reloaded();
        match name {
            "get_setup_status" => {
                let mut d = actions::doctor(ctx, true);
                if d["configured"] != true {
                    d["guidance"] = Value::String(self.setup_guidance(&McpError::NotConfigured));
                }
                text_result(&d, false)
            }
            "list_runbooks" => {
                let q = args
                    .get("query")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_lowercase();
                let rbs: Vec<Value> = ctx
                    .runbooks()
                    .iter()
                    .filter(|r| {
                        q.is_empty()
                            || r.id.to_lowercase().contains(&q)
                            || r.title.to_lowercase().contains(&q)
                            || r.services
                                .iter()
                                .chain(r.tags.iter())
                                .any(|s| s.to_lowercase().contains(&q))
                    })
                    .map(|r| r.summary_json())
                    .collect();
                text_result(&json!({"runbooks": rbs, "dirs": ctx.runbook_dirs()}), false)
            }
            "get_runbook" => {
                let id = args.get("id").and_then(Value::as_str).unwrap_or("");
                match ctx.runbooks().into_iter().find(|r| r.id == id) {
                    Some(r) => text_result(&r.full_json(), false),
                    None => error_result(&format!("no runbook with id {id:?}")),
                }
            }
            "match_runbook" => self.match_runbook(args),
            "save_runbook" => {
                let input = runbooks::save_input_from_json(args);
                let audit_args = json!({"id": input.id, "title": input.title, "scope": input.scope, "autonomy": input.autonomy, "replace": input.replace});
                let intent =
                    match audit::intent(&ctx.paths, "mcp", "save_runbook", None, &audit_args) {
                        Ok(i) => i,
                        Err(e) => return error_result(&e),
                    };
                match runbooks::save(&ctx.paths, &ctx.cwd, &input, Writer::Agent) {
                    Ok(p) => {
                        let _ = audit::outcome(
                            &ctx.paths,
                            &intent,
                            "mcp",
                            "save_runbook",
                            None,
                            true,
                            &p.display().to_string(),
                        );
                        text_result(
                            &json!({"ok": true, "path": p.display().to_string(), "autonomy": input.autonomy.clone().unwrap_or_else(|| "confirm".into())}),
                            false,
                        )
                    }
                    Err(e) => {
                        let _ = audit::outcome(
                            &ctx.paths,
                            &intent,
                            "mcp",
                            "save_runbook",
                            None,
                            false,
                            &e,
                        );
                        error_result(&e)
                    }
                }
            }
            "validate_runbook" => {
                let problems = match args.get("content").and_then(Value::as_str) {
                    Some(text) => runbooks::validate_text(text),
                    None => runbooks::validate(&runbooks::save_input_from_json(args)),
                };
                text_result(
                    &json!({"valid": problems.is_empty(), "problems": problems}),
                    false,
                )
            }
            _ => error_result(&format!("unknown local tool {name}")),
        }
    }

    fn match_runbook(&self, args: &Map<String, Value>) -> Value {
        let ctx = &self.ctx.reloaded();
        let s = |k: &str| {
            args.get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let incident_id = s("incident_id");
        if !incident_id.is_empty() && s("title").is_empty() {
            if !actions::valid_id(&incident_id) {
                return error_result("invalid incident_id");
            }
            return match self
                .backend()
                .and_then(|b| actions::match_for_incident(ctx, b.as_ref(), &incident_id))
            {
                Ok(v) => text_result(&with_guidance(v), false),
                Err(e) => error_result(&self.setup_guidance(&e)),
            };
        }
        let input = MatchInput {
            title: s("title"),
            service_id: String::new(),
            service_name: s("service"),
            texts: vec![s("text")],
            runbook_url: Some(s("runbook_url")).filter(|u| !u.is_empty()),
        };
        let m = runbooks::match_runbook(&ctx.runbooks(), &input);
        let v = json!({
            "incident_id": Some(incident_id).filter(|i| !i.is_empty()),
            "matched_runbook": m.as_ref().map(|m| m.runbook.match_json()),
            "autonomy_mode": runbooks::autonomy_mode(m.as_ref().map(|m| &m.runbook)),
            "score": m.as_ref().map(|m| m.score),
            "reasons": m.as_ref().map(|m| m.reasons.clone()).unwrap_or_default(),
        });
        text_result(&with_guidance(v), false)
    }

    fn call_remote(&self, name: &str, args: Value) -> Value {
        let tools = match self.remote_tools() {
            Ok(t) => t,
            Err(e) => return error_result(&self.setup_guidance(&e)),
        };
        let Some(tool) = tools.iter().find(|t| t.name == name) else {
            return error_result(&format!("unknown tool {name}"));
        };
        let write = !tool.is_read_only();
        let incident_id = args
            .get("incident_id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| find_incident_ids(&args));
        let intent = if write {
            match audit::intent(&self.ctx.paths, "mcp", name, incident_id.as_deref(), &args) {
                Ok(i) => Some(i),
                Err(e) => return error_result(&e),
            }
        } else {
            None
        };
        let backend = match self.backend() {
            Ok(b) => b,
            Err(e) => return error_result(&self.setup_guidance(&e)),
        };
        let res = backend.call(name, args);
        if write {
            cache::invalidate(&self.ctx.paths);
        }
        match res {
            Ok(r) => {
                if let Some(i) = &intent {
                    let ok = !crate::remote_mcp::result_is_error(&r);
                    let _ = audit::outcome(
                        &self.ctx.paths,
                        i,
                        "mcp",
                        name,
                        incident_id.as_deref(),
                        ok,
                        if ok { "ok" } else { "tool error" },
                    );
                }
                r
            }
            Err(e) => {
                if let Some(i) = &intent {
                    let _ = audit::outcome(
                        &self.ctx.paths,
                        i,
                        "mcp",
                        name,
                        incident_id.as_deref(),
                        false,
                        &e.to_string(),
                    );
                }
                if matches!(e, McpError::Unauthorized(_) | McpError::NotConfigured) {
                    *self.backend.lock().unwrap() = None;
                    error_result(&self.setup_guidance(&e))
                } else {
                    error_result(&e.to_string())
                }
            }
        }
    }

    pub fn call_tool(&self, name: &str, args: Value) -> Value {
        if is_local(name) {
            let m = args.as_object().cloned().unwrap_or_default();
            return self.call_local(name, &m);
        }
        self.call_remote(name, args)
    }

    pub fn handle(&self, req: &Value) -> Option<Value> {
        let id = req.get("id").filter(|v| !v.is_null()).cloned()?;
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "initialize" => {
                let asked = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let proto = if SUPPORTED_PROTOCOLS.contains(&asked) {
                    asked
                } else {
                    "2025-06-18"
                };
                Ok(json!({
                    "protocolVersion": proto,
                    "serverInfo": {"name": "vitruvian-pagerduty-mcp", "title": "PagerDuty (pdctl)", "version": crate::VERSION},
                    "instructions": INSTRUCTIONS,
                    "capabilities": {"tools": {"listChanged": false}}
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": self.list_tools()})),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                if name.is_empty() {
                    Err((-32602, "tools/call needs a name".to_string()))
                } else {
                    let args = params
                        .get("arguments")
                        .cloned()
                        .unwrap_or_else(|| json!({}));
                    Ok(self.call_tool(name, args))
                }
            }
            "resources/list" => Ok(json!({"resources": []})),
            "prompts/list" => Ok(json!({"prompts": []})),
            _ => Err((-32601, format!("Method not found: {method}"))),
        };
        Some(match result {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err((code, message)) => {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
            }
        })
    }

    /// Serve newline-delimited JSON-RPC on stdin/stdout.
    pub fn run_stdio(&self) -> std::io::Result<()> {
        let stdin = std::io::stdin();
        let mut stdout = std::io::stdout();
        for line in stdin.lock().lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let resp = match serde_json::from_str::<Value>(&line) {
                Ok(Value::Array(batch)) => {
                    let out: Vec<Value> = batch.iter().filter_map(|r| self.handle(r)).collect();
                    if out.is_empty() {
                        None
                    } else {
                        Some(Value::Array(out))
                    }
                }
                Ok(req) => self.handle(&req),
                Err(_) => Some(
                    json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}}),
                ),
            };
            if let Some(r) = resp {
                writeln!(stdout, "{r}")?;
                stdout.flush()?;
            }
        }
        Ok(())
    }
}

fn find_incident_ids(args: &Value) -> Option<String> {
    let ids = args.get("incident_ids").or_else(|| {
        args.as_object()
            .and_then(|m| m.values().find_map(|v| v.get("incident_ids")))
    })?;
    let list: Vec<&str> = ids.as_array()?.iter().filter_map(Value::as_str).collect();
    if list.is_empty() {
        None
    } else {
        Some(list.join(","))
    }
}

fn with_guidance(mut v: Value) -> Value {
    let autonomous = v["autonomy_mode"] == "autonomous";
    v["guidance"] = Value::String(if autonomous {
        "Autonomous SRE mode: acknowledge, follow the runbook's diagnosis and remediation, verify recovery, add a summary note, then resolve. Escalate to the human if remediation or verification fails.".to_string()
    } else {
        "Human-in-the-loop: run read-only diagnostics, propose actions and wait for approval. Once resolved, draft a runbook with save_runbook (autonomy confirm).".to_string()
    });
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Credentials, Paths};
    use crate::remote_mcp::{mock, RemoteMcp};
    use crate::util::testutil::temp_dir;

    fn ctx(name: &str, server: Option<&mock::Server>) -> Ctx {
        let dir = temp_dir(name);
        let paths = Paths::at(dir.join("home"));
        let cfg = match server {
            Some(s) => Config {
                endpoint: Some(format!("{}/mcp", s.url)),
                api_base: Some(format!("{}/rest", s.url)),
                ..Config::default()
            },
            None => Config::default(),
        };
        if server.is_some() {
            Credentials {
                api_token: Some(mock::TOKEN.into()),
                oauth: None,
            }
            .save(&paths)
            .unwrap();
        }
        Ctx {
            paths,
            cfg,
            cwd: dir.join("repo"),
        }
    }

    fn unconfigured_server(name: &str) -> Server {
        Server::with_factory(ctx(name, None), Box::new(|| Err(McpError::NotConfigured)))
    }

    fn mock_server(name: &str, server: &mock::Server) -> Server {
        let url = server.url.clone();
        Server::with_factory(
            ctx(name, Some(server)),
            Box::new(move || {
                Ok(Arc::new(RemoteMcp::new(
                    &format!("{url}/mcp"),
                    &format!("{url}/rest"),
                    mock::auth_header(),
                )?) as Arc<dyn Backend>)
            }),
        )
    }

    fn call(s: &Server, name: &str, args: Value) -> Value {
        s.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}}))
            .unwrap()["result"]
            .clone()
    }

    #[test]
    fn works_before_setup_with_guidance() {
        let s = unconfigured_server("mcp-unconf");
        let init = s.handle(&json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-03-26"}})).unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert!(s
            .handle(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .is_none());
        let list = s
            .handle(&json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
            .unwrap();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(names.len(), 6);
        assert!(names.contains(&"match_runbook"));
        let r = call(&s, "list_incidents", json!({}));
        assert_eq!(r["isError"], true);
        assert!(r["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("pdctl setup"));
        let unknown = s
            .handle(&json!({"jsonrpc":"2.0","id":2,"method":"nope"}))
            .unwrap();
        assert_eq!(unknown["error"]["code"], -32601);
    }

    #[test]
    fn proxies_remote_tools_and_audits_writes() {
        let server = mock::pagerduty(mock::PdOptions {
            sse: true,
            snooze_tool: false,
        });
        let s = mock_server("mcp-proxy", &server);
        let list = s
            .handle(&json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
            .unwrap();
        let names: Vec<String> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        assert!(names.contains(&"manage_incidents".to_string()));
        assert!(names.contains(&"save_runbook".to_string()));
        // A read is not audited.
        let r = call(&s, "list_incidents", json!({"query_model": {}}));
        assert_eq!(r["isError"], false);
        assert!(audit::tail(&s.ctx.paths, 10).is_empty());
        // A write is audited (intent + outcome) and drops the cache.
        cache::write(&s.ctx.paths, &json!({"x": 1})).unwrap();
        let r = call(
            &s,
            "manage_incidents",
            json!({"manage_request": {"incident_ids": ["P1"], "status": "acknowledged"}}),
        );
        assert_eq!(r["isError"], false);
        let entries = audit::tail(&s.ctx.paths, 10);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["operation"], "manage_incidents");
        assert_eq!(entries[0]["incident_id"], "P1");
        assert!(cache::read_fresh(&s.ctx.paths, 25).is_none());
    }

    #[test]
    fn remote_writes_fail_closed() {
        let server = mock::pagerduty(mock::PdOptions {
            sse: false,
            snooze_tool: false,
        });
        let s = mock_server("mcp-closed", &server);
        s.ctx.paths.ensure().unwrap();
        std::fs::create_dir_all(s.ctx.paths.audit_file()).unwrap();
        let r = call(
            &s,
            "add_note_to_incident",
            json!({"incident_id": "P1", "note": "x"}),
        );
        assert_eq!(r["isError"], true);
        assert!(r["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("audit log"));
        let calls = server
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.json()["params"]["name"] == "add_note_to_incident")
            .count();
        assert_eq!(calls, 0);
    }

    #[test]
    fn runbook_tools_round_trip() {
        let s = unconfigured_server("mcp-runbooks");
        let r = call(
            &s,
            "save_runbook",
            json!({"title": "Disk full", "services": ["database"], "alert_patterns": ["disk full"], "body": "df -h"}),
        );
        assert_eq!(r["isError"], false, "{r}");
        assert_eq!(r["structuredContent"]["autonomy"], "confirm");
        let r = call(
            &s,
            "save_runbook",
            json!({"title": "Other", "services": ["x"], "body": "b", "autonomy": "auto"}),
        );
        assert_eq!(r["isError"], true);
        let r = call(&s, "list_runbooks", json!({}));
        assert_eq!(
            r["structuredContent"]["runbooks"].as_array().unwrap().len(),
            1
        );
        let r = call(&s, "get_runbook", json!({"id": "disk-full"}));
        assert!(r["structuredContent"]["body"]
            .as_str()
            .unwrap()
            .contains("df -h"));
        let r = call(
            &s,
            "match_runbook",
            json!({"title": "Disk full on db-1", "service": "database"}),
        );
        assert_eq!(r["structuredContent"]["matched_runbook"]["id"], "disk-full");
        assert_eq!(r["structuredContent"]["autonomy_mode"], "human_in_the_loop");
        let r = call(&s, "validate_runbook", json!({"content": "no frontmatter"}));
        assert_eq!(r["structuredContent"]["valid"], false);
        let r = call(&s, "get_setup_status", json!({}));
        assert_eq!(r["structuredContent"]["configured"], false);
        assert!(r["structuredContent"]["guidance"]
            .as_str()
            .unwrap()
            .contains("pdctl login"));
        // save_runbook went through the audit log.
        assert_eq!(
            audit::tail(&s.ctx.paths, 10)
                .iter()
                .filter(|e| e["operation"] == "save_runbook")
                .count(),
            4
        );
    }

    #[test]
    fn reloads_runbook_dirs_from_config_without_restart() {
        let s = unconfigured_server("mcp-reload-cfg");
        assert_eq!(
            call(&s, "list_runbooks", json!({}))["structuredContent"]["runbooks"]
                .as_array()
                .unwrap()
                .len(),
            0
        );

        let extra_dir = s.ctx.paths.home.join("repo-runbooks");
        std::fs::create_dir_all(&extra_dir).unwrap();
        std::fs::write(
            extra_dir.join("node-freeze.md"),
            "---\nid: node-freeze\ntitle: Node freeze\nservices: [\"Homelab\"]\nalert_patterns: [\"KubeNodeUnreachable\"]\nautonomy: auto\n---\n\n## Symptoms\nFreeze\n",
        )
        .unwrap();

        Config {
            runbook_dirs: vec![extra_dir.display().to_string()],
            ..Config::default()
        }
        .save(&s.ctx.paths)
        .unwrap();

        let listed = call(&s, "list_runbooks", json!({}));
        let rbs = listed["structuredContent"]["runbooks"].as_array().unwrap();
        assert_eq!(rbs.len(), 1);
        assert_eq!(rbs[0]["id"], "node-freeze");
        assert_eq!(rbs[0]["source"], "configured");

        let fetched = call(&s, "get_runbook", json!({"id": "node-freeze"}));
        assert_eq!(fetched["isError"], false, "{fetched}");
        assert_eq!(fetched["structuredContent"]["id"], "node-freeze");

        let matched = call(
            &s,
            "match_runbook",
            json!({"title": "KubeNodeUnreachable on fedora", "service": "Homelab"}),
        );
        assert_eq!(
            matched["structuredContent"]["matched_runbook"]["id"],
            "node-freeze"
        );
        assert_eq!(matched["structuredContent"]["autonomy_mode"], "autonomous");

        let setup = call(&s, "get_setup_status", json!({}));
        assert_eq!(setup["structuredContent"]["runbooks_count"], 1);
        assert!(setup["structuredContent"]["runbook_dirs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d.as_str() == Some(&extra_dir.display().to_string())));
    }
}
