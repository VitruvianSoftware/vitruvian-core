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

//! `pilot-brain mcp`: Freefall's MCP tools (`freefall/mcp`) for Vitruvian
//! Pilot, over stdio (JSON-RPC 2.0, one message per line). Other agents
//! (Claude Code, Codex, Cursor) watch the screen and start Pilot tasks with
//! them; each tool goes through the brain's owner-only control channel
//! (`control`) to the session of the Pilot app, so every action passes the
//! same safety gate, in the same mode, as the app's own.
//!
//! There is no local fallback: when Pilot is not running in Vitruvian
//! Atrium, every tool says so.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};

use crate::control::{self, Refusal};

/// What a tool says when no Pilot app session is there to answer.
pub const NOT_RUNNING: &str =
    "Vitruvian Pilot is not running: open Pilot in Vitruvian Atrium, then try again.";

/// The protocol versions this server speaks, newest first.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const MODES: [&str; 4] = ["dry-run", "background", "drive", "guide"];

/// Where tool calls go: the brain's control channel, or a test's fake.
pub trait Bridge: Send + Sync {
    /// One control request: Ok its value, Err the message the tool shows.
    fn call(&self, op: &str, args: Map<String, Value>) -> Result<Value, String>;
}

/// The control socket of the brain the Pilot app started.
pub struct SocketBridge {
    /// `~/.freefall`, checked private on every call (`socket_path`).
    dir: Result<PathBuf, String>,
    /// The brain ports to try, in order: `FREEFALL_PORT`, else the app's
    /// brain (started with `--port 0`), then a brain started by hand (8765).
    ports: Result<Vec<u16>, String>,
}

impl SocketBridge {
    pub fn from_env() -> SocketBridge {
        let ports = match std::env::var("FREEFALL_PORT") {
            Ok(p) if !p.trim().is_empty() => p
                .trim()
                .parse::<u16>()
                .map(|p| vec![p])
                .map_err(|_| format!("FREEFALL_PORT is not a port: {p}")),
            _ => Ok(vec![0, 8765]),
        };
        SocketBridge {
            dir: control::default_dir().map_err(|e| e.to_string()),
            ports,
        }
    }

    pub fn new(dir: PathBuf, ports: Vec<u16>) -> SocketBridge {
        SocketBridge {
            dir: Ok(dir),
            ports: Ok(ports),
        }
    }
}

impl Bridge for SocketBridge {
    fn call(&self, op: &str, args: Map<String, Value>) -> Result<Value, String> {
        let dir = self.dir.as_ref().map_err(Clone::clone)?;
        for &port in self.ports.as_ref().map_err(Clone::clone)? {
            let path = control::socket_path(dir, port).map_err(|e| e.to_string())?;
            match control::request(&path, op, args.clone()) {
                Ok(v) => return Ok(v),
                Err(Refusal::Offline) => continue,
                Err(Refusal::Error(e)) => return Err(e),
            }
        }
        Err(NOT_RUNNING.into())
    }
}

fn mode_schema(nullable: bool) -> Value {
    let modes = json!({"type": "string", "enum": MODES});
    if nullable {
        json!({"anyOf": [modes, {"type": "null"}], "default": null})
    } else {
        modes
    }
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required})
}

/// `tools/list`: Freefall's tools, as Pilot's.
pub fn tools() -> Value {
    let nullable_string = json!({"anyOf": [{"type": "string"}, {"type": "null"}], "default": null});
    let decision = json!({
        "type": "object",
        "properties": {
            "name": {"type": "string"},
            "kind": {"type": "string", "enum": ["predicate", "score"]},
            "instructions": {"type": "string"},
            "levels": {"anyOf": [{"type": "integer", "minimum": 2, "maximum": 10}, {"type": "null"}], "default": null},
        },
        "required": ["name", "kind", "instructions"],
    });
    let tool = |name: &str, description: &str, schema: Value| json!({"name": name, "description": description, "inputSchema": schema});
    json!([
        tool(
            "pilot_observe",
            "Return the latest JPEG, frame sequence, mode, label and task states.",
            object(json!({}), &[]),
        ),
        tool(
            "pilot_run_task",
            "Start a task in `mode`, or in Pilot's current mode. Poll pilot_task_status with \
             task_id. Drive needs explicit consent in the Pilot app.",
            object(
                json!({
                    "text": {"type": "string"},
                    "mode": mode_schema(true),
                    "provider": nullable_string,
                    "decider": nullable_string,
                }),
                &["text"],
            ),
        ),
        tool(
            "pilot_task_status",
            "Look up one task by the numeric task_id pilot_run_task returned, as `id`: its state, \
             notes and outcome (\"needs_input\" when it ended on a question for the user, \
             \"completed\", \"stopped\", or null while running). Treat the id as an opaque number. \
             After a reconnect, a brain restart or an upgrade an earlier id may be unknown; then \
             its outcome is unavailable, so check what actually happened before submitting the \
             task again. An unknown id never answers for another task.",
            object(json!({"id": {"type": "integer"}}), &["id"]),
        ),
        tool(
            "pilot_tasks",
            "List this session's active, queued, done and stopped tasks. Each has `outcome`: \
             \"needs_input\" (done on a question for the user: bring it back to them), \
             \"completed\", \"stopped\", or null while active or queued.",
            object(json!({}), &[]),
        ),
        tool(
            "pilot_act",
            "Run validated command lines in order through safety in the current mode. \
             Coordinates are JPEG pixels.",
            object(
                json!({"lines": {"type": "array", "items": {"type": "string"}}}),
                &["lines"],
            ),
        ),
        tool(
            "pilot_point",
            "Hand one short mouse step, e.g. 'Click the \"Apply\" button', to the pointer lane \
             (Dexter). Its clicks, moves and scrolls run through safety in the current mode. Needs \
             Pilot's pointer lane (FREEFALL_POINTER) and Pilot capturing one target app.",
            object(json!({"instruction": {"type": "string"}}), &["instruction"]),
        ),
        tool(
            "pilot_decide",
            "Ask predicate or score (levels) questions about the screen without acting.",
            object(
                json!({"questions": {"type": "array", "items": decision}}),
                &["questions"],
            ),
        ),
        tool(
            "pilot_stop",
            "Cancel the current task and pending commands. A fresh frame is required to resume.",
            object(json!({}), &[]),
        ),
        tool(
            "pilot_set_mode",
            "Select a supported input mode while idle. Only the Pilot app can grant Drive consent.",
            object(json!({"mode": mode_schema(false)}), &["mode"]),
        ),
    ])
}

/// A tool's arguments, checked against its schema, as the control request
/// they become: (op, args). Err: why they do not fit.
fn request_for(
    name: &str,
    args: &Map<String, Value>,
) -> Result<(&'static str, Map<String, Value>), String> {
    let string = |k: &str| match args.get(k) {
        Some(Value::String(s)) => Ok(s.clone()),
        _ => Err(format!("{k} must be a string")),
    };
    let nullable = |k: &str| match args.get(k) {
        None | Some(Value::Null) => Ok(Value::Null),
        Some(Value::String(s)) => Ok(json!(s)),
        _ => Err(format!("{k} must be a string or null")),
    };
    let mode = |v: Option<&Value>, nullable: bool| match v {
        None | Some(Value::Null) if nullable => Ok(Value::Null),
        Some(Value::String(m)) if MODES.contains(&m.as_str()) => Ok(json!(m)),
        _ => Err(format!("mode must be one of {}", MODES.join(", "))),
    };
    let to_map = |v: Value| match v {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    Ok(match name {
        "pilot_observe" => ("observe", Map::new()),
        "pilot_tasks" => ("tasks", Map::new()),
        "pilot_stop" => ("stop", Map::new()),
        "pilot_run_task" => (
            "run_task",
            to_map(json!({
                "text": string("text")?,
                "mode": mode(args.get("mode"), true)?,
                "provider": nullable("provider")?,
                "decider": nullable("decider")?,
            })),
        ),
        "pilot_task_status" => {
            let id = args
                .get("id")
                .and_then(|v| {
                    v.as_i64()
                        .or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64))
                })
                .ok_or("id must be an integer")?;
            ("task_status", to_map(json!({ "id": id })))
        }
        "pilot_act" => {
            let lines = match args.get("lines") {
                Some(Value::Array(items)) if items.iter().all(Value::is_string) => items.clone(),
                _ => return Err("lines must be a list of strings".into()),
            };
            ("act", to_map(json!({ "lines": lines })))
        }
        "pilot_point" => {
            let instruction = freefall_pycompat::text::strip(&string("instruction")?).to_string();
            if instruction.is_empty() {
                // Otherwise the empty line reaches the command parser and comes back
                // as "invalid command batch", which names neither the tool nor the argument.
                return Err("point needs an instruction, e.g. 'Click the \"Apply\" button'".into());
            }
            let quoted = instruction.replace('\\', "\\\\").replace('"', "\\\"");
            (
                "act",
                to_map(json!({ "lines": [format!("point \"{quoted}\"")] })),
            )
        }
        "pilot_decide" => {
            let Some(Value::Array(qs)) = args.get("questions") else {
                return Err("questions must be a list".into());
            };
            let mut questions = vec![];
            for q in qs {
                let field = |k: &str| q.get(k).and_then(Value::as_str).map(String::from);
                let (Some(name), Some(kind), Some(instructions)) =
                    (field("name"), field("kind"), field("instructions"))
                else {
                    return Err("each question needs a name, a kind and instructions".into());
                };
                if !["predicate", "choice", "score"].contains(&kind.as_str()) {
                    return Err("kind must be predicate, choice or score".into());
                }
                let levels = match q.get("levels") {
                    None | Some(Value::Null) => Value::Null,
                    Some(v) if v.as_u64().is_some_and(|l| (2..=10).contains(&l)) => v.clone(),
                    Some(_) => return Err("levels must be an integer from 2 to 10".into()),
                };
                let options = match q.get("options") {
                    None | Some(Value::Null) => Value::Null,
                    Some(Value::Array(o)) if o.iter().all(Value::is_string) => json!(o),
                    Some(_) => return Err("options must be a list of strings".into()),
                };
                questions.push(
                    json!({"name": name, "kind": kind, "instructions": instructions,
                                      "options": options, "levels": levels}),
                );
            }
            ("decide", to_map(json!({ "questions": questions })))
        }
        "pilot_set_mode" => (
            "set_mode",
            to_map(json!({ "mode": mode(args.get("mode"), false)? })),
        ),
        other => return Err(format!("Unknown tool: {other}")),
    })
}

fn text(t: String) -> Value {
    json!({"type": "text", "text": t})
}

/// `tools/call`'s result: the tool's content, or its error.
pub fn call_tool(bridge: &dyn Bridge, name: &str, args: &Map<String, Value>) -> Value {
    let failed = |why: String| json!({"content": [text(format!("Error executing tool {name}: {why}"))], "isError": true});
    let (op, request) = match request_for(name, args) {
        Ok(r) => r,
        Err(why) if why.starts_with("Unknown tool") => {
            return json!({"content": [text(why)], "isError": true});
        }
        Err(why) => return failed(why),
    };
    let value = match bridge.call(op, request) {
        Ok(v) => v,
        Err(why) => return failed(why),
    };
    if op == "observe" {
        let mut data = match value {
            Value::Object(m) => m,
            _ => return failed("the brain sent no frame".into()),
        };
        let Some(Value::String(jpeg)) = data.remove("jpeg") else {
            return failed("the brain sent no frame".into());
        };
        return json!({"content": [
            text(Value::Object(data).to_string()),
            {"type": "image", "data": jpeg, "mimeType": "image/jpeg"},
        ], "isError": false});
    }
    json!({"content": [text(value.to_string())], "isError": false})
}

fn reply(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// What to answer one message with (None: a notification or a response,
/// which get no answer). tools/call runs on the bridge, so `serve_stdio`
/// hands it to `call_tool` off the reading thread instead.
pub fn handle(bridge: &dyn Bridge, msg: &Value) -> Option<Value> {
    let Some(method) = msg.get("method").and_then(Value::as_str) else {
        // A response to a request this server never sends, or junk.
        return match msg.get("id") {
            Some(id) if msg.get("result").is_none() && msg.get("error").is_none() => {
                Some(error(id, -32600, "Invalid Request"))
            }
            _ => None,
        };
    };
    let id = msg.get("id")?;
    let params = msg.get("params").cloned().unwrap_or(json!({}));
    Some(match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let version = asked
                .filter(|v| PROTOCOL_VERSIONS.contains(v))
                .unwrap_or(PROTOCOL_VERSIONS[0]);
            reply(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "vitruvian-pilot", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": "Vitruvian Pilot's screen tools. Pilot must be running in Vitruvian Atrium; \
                                     every action goes through Pilot's safety gate in Pilot's current mode.",
                }),
            )
        }
        "ping" => reply(id, json!({})),
        "tools/list" => reply(id, json!({ "tools": tools() })),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(error(id, -32602, "Invalid params: name is required"));
            };
            let args = match params.get("arguments") {
                None | Some(Value::Null) => Map::new(),
                Some(Value::Object(m)) => m.clone(),
                Some(_) => {
                    return Some(error(
                        id,
                        -32602,
                        "Invalid params: arguments must be an object",
                    ));
                }
            };
            reply(id, call_tool(bridge, name, &args))
        }
        _ => error(id, -32601, "Method not found"),
    })
}

/// Serves MCP on stdin and stdout until stdin closes. Each tools/call runs
/// on its own thread (a task can wait on the user's confirmation), so ping
/// and the other requests are answered meanwhile.
pub fn serve_stdio(bridge: Arc<dyn Bridge>) -> std::io::Result<()> {
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let send = |out: &Mutex<std::io::Stdout>, v: &Value| {
        let mut o = out.lock().unwrap();
        let _ = writeln!(o, "{v}");
        let _ = o.flush();
    };
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => {
                send(&out, &error(&Value::Null, -32700, "Parse error"));
                continue;
            }
        };
        if !msg.is_object() {
            send(&out, &error(&Value::Null, -32600, "Invalid Request"));
            continue;
        }
        if msg.get("method").and_then(Value::as_str) == Some("tools/call")
            && msg.get("id").is_some()
        {
            let (bridge, out) = (Arc::clone(&bridge), Arc::clone(&out));
            std::thread::spawn(move || {
                if let Some(answer) = handle(bridge.as_ref(), &msg) {
                    send(&out, &answer);
                }
            });
            continue;
        }
        if let Some(answer) = handle(bridge.as_ref(), &msg) {
            send(&out, &answer);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers each op from a table and keeps every request.
    #[derive(Default)]
    struct Fake {
        answers: Map<String, Value>,
        error: Option<String>,
        calls: Mutex<Vec<(String, Map<String, Value>)>>,
    }

    impl Bridge for Fake {
        fn call(&self, op: &str, args: Map<String, Value>) -> Result<Value, String> {
            self.calls.lock().unwrap().push((op.into(), args));
            match &self.error {
                Some(e) => Err(e.clone()),
                None => Ok(self.answers.get(op).cloned().unwrap_or(Value::Null)),
            }
        }
    }

    fn rpc(bridge: &dyn Bridge, method: &str, params: Value) -> Value {
        handle(
            bridge,
            &json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params}),
        )
        .unwrap()
    }

    fn call(bridge: &dyn Bridge, name: &str, args: Value) -> Value {
        rpc(
            bridge,
            "tools/call",
            json!({"name": name, "arguments": args}),
        )["result"]
            .clone()
    }

    #[test]
    fn initialize_names_the_server_and_agrees_a_version() {
        let fake = Fake::default();
        let r = rpc(
            &fake,
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {},
                                                 "clientInfo": {"name": "t", "version": "1"}}),
        );
        assert_eq!(r["id"], 7);
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(r["result"]["serverInfo"]["name"], "vitruvian-pilot");
        assert!(r["result"]["capabilities"]["tools"].is_object());
        let r = rpc(
            &fake,
            "initialize",
            json!({"protocolVersion": "1999-01-01"}),
        );
        assert_eq!(r["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
        // Notifications get no answer.
        assert_eq!(
            handle(
                &fake,
                &json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
            ),
            None
        );
        assert_eq!(rpc(&fake, "ping", json!({}))["result"], json!({}));
        assert_eq!(
            rpc(&fake, "resources/list", json!({}))["error"]["code"],
            -32601
        );
    }

    #[test]
    fn tools_list_has_every_tool_with_a_schema() {
        let r = rpc(&Fake::default(), "tools/list", json!({}));
        let tools = r["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            [
                "pilot_observe",
                "pilot_run_task",
                "pilot_task_status",
                "pilot_tasks",
                "pilot_act",
                "pilot_point",
                "pilot_decide",
                "pilot_stop",
                "pilot_set_mode"
            ]
        );
        for t in tools {
            assert_eq!(t["inputSchema"]["type"], "object", "{t}");
            assert!(
                !t["description"].as_str().unwrap().contains("freefall_"),
                "{t}"
            );
        }
        let run = &tools[1]["inputSchema"];
        assert_eq!(run["required"], json!(["text"]));
        assert_eq!(run["properties"]["mode"]["anyOf"][0]["enum"], json!(MODES));
    }

    #[test]
    fn observe_returns_the_frame_as_an_image() {
        let mut fake = Fake::default();
        fake.answers.insert(
            "observe".into(),
            json!({"jpeg": "/9j/AA==", "seq": 3, "label": "Listening", "mode": "dry-run", "tasks": []}),
        );
        let r = call(&fake, "pilot_observe", json!({}));
        assert_eq!(r["isError"], false);
        let text: Value = serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            text,
            json!({"seq": 3, "label": "Listening", "mode": "dry-run", "tasks": []})
        );
        assert_eq!(
            r["content"][1],
            json!({"type": "image", "data": "/9j/AA==", "mimeType": "image/jpeg"})
        );
    }

    #[test]
    fn tools_become_control_requests() {
        let mut fake = Fake::default();
        fake.answers.insert("act".into(), json!(["click 1 2"]));
        let r = call(&fake, "pilot_act", json!({"lines": ["click 1 2"]}));
        assert_eq!(
            r,
            json!({"content": [{"type": "text", "text": "[\"click 1 2\"]"}], "isError": false})
        );
        call(
            &fake,
            "pilot_point",
            json!({"instruction": "  Click the \"Apply\" button \\ "}),
        );
        call(&fake, "pilot_run_task", json!({"text": "open notes"}));
        call(&fake, "pilot_task_status", json!({"id": 12}));
        call(&fake, "pilot_set_mode", json!({"mode": "background"}));
        call(
            &fake,
            "pilot_decide",
            json!({"questions": [{"name": "q", "kind": "score", "instructions": "i", "levels": 3}]}),
        );
        let calls = fake.calls.lock().unwrap().clone();
        let as_json: Vec<Value> = calls.into_iter().map(|(op, a)| json!([op, a])).collect();
        assert_eq!(
            as_json,
            vec![
                json!(["act", {"lines": ["click 1 2"]}]),
                json!(["act", {"lines": ["point \"Click the \\\"Apply\\\" button \\\\\""]}]),
                json!(["run_task", {"text": "open notes", "mode": null, "provider": null, "decider": null}]),
                json!(["task_status", {"id": 12}]),
                json!(["set_mode", {"mode": "background"}]),
                json!(["decide", {"questions": [{"name": "q", "kind": "score", "instructions": "i",
                                                 "options": null, "levels": 3}]}]),
            ]
        );
    }

    #[test]
    fn errors_come_back_as_tool_errors() {
        let fake = Fake {
            error: Some("busy, stop the active task first".into()),
            ..Fake::default()
        };
        let r = call(&fake, "pilot_stop", json!({}));
        assert_eq!(r["isError"], true);
        assert_eq!(
            r["content"][0]["text"],
            "Error executing tool pilot_stop: busy, stop the active task first"
        );
        // Bad arguments never reach the brain.
        let fresh = Fake::default();
        for (name, args) in [
            ("pilot_act", json!({"lines": "click 1 2"})),
            ("pilot_point", json!({"instruction": "   "})),
            ("pilot_set_mode", json!({"mode": "turbo"})),
            ("pilot_run_task", json!({})),
            ("pilot_task_status", json!({"id": "seven"})),
            (
                "pilot_decide",
                json!({"questions": [{"name": "q", "kind": "score", "instructions": "i", "levels": 1}]}),
            ),
        ] {
            assert_eq!(call(&fresh, name, args)["isError"], true, "{name}");
        }
        assert!(fresh.calls.lock().unwrap().is_empty());
        let unknown = call(&fresh, "freefall_observe", json!({}));
        assert_eq!(
            unknown["content"][0]["text"],
            "Unknown tool: freefall_observe"
        );
    }

    #[test]
    fn no_brain_says_pilot_is_not_running() {
        let dir = std::env::var_os("TEST_TMPDIR")
            .map(PathBuf::from)
            .filter(|p| p.as_os_str().len() < 60)
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join(format!("pbm-{}", std::process::id()))
            .join(".freefall");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
        let bridge = SocketBridge::new(dir, vec![0, 8765]);
        let r = call(&bridge, "pilot_tasks", json!({}));
        assert_eq!(r["isError"], true);
        assert_eq!(
            r["content"][0]["text"],
            format!("Error executing tool pilot_tasks: {NOT_RUNNING}")
        );
    }
}
