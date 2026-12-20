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

//! Outbound stdio JSON-RPC 2.0 MCP client for user-allow-listed local MCP servers.
//!
//! Servers are configured exclusively in `<ToolData>/fastlane/settings.json`
//! (never derived from untrusted prompts or web content). Each child process
//! runs from a verified absolute executable path, in its own process group
//! (killed on timeout or drop), with an allow-listed minimal environment (no
//! Pilot API keys, ambient tokens, or owner tokens), bounded line reads, and
//! capped redacted output.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::providers::redact::{error_line, redact};

use super::web::{neutralize_fence_body, sanitize_tag_attr};

const MCP_PROTOCOL_VERSION: &str = "2025-06-18";
const DEFAULT_CALL_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_TOOL_OUTPUT_CHARS: usize = 16_000;
const MAX_CATALOG_CHARS: usize = 24_000;
const MAX_LINE_BYTES: usize = 512 * 1024;
const MAX_SERVER_ARGS: usize = 64;
const MAX_ARG_BYTES: usize = 4096;

/// Minimal allow-listed environment variables forwarded to external MCP servers
/// and Shortcuts. Every other variable (API keys, owner tokens, cloud/git
/// tokens, proxy credentials, SSH agent sockets) is dropped via `env_clear()`.
pub const ALLOWED_CHILD_ENVS: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TMPDIR",
    "TERM",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
];

/// Current effective user ID on Unix.
pub fn current_euid() -> u32 {
    #[cfg(unix)]
    {
        // SAFETY: `geteuid` has no preconditions and never fails.
        unsafe { libc::geteuid() }
    }
    #[cfg(not(unix))]
    {
        0
    }
}

/// Clears the child process environment and re-adds only [`ALLOWED_CHILD_ENVS`].
pub fn apply_clean_child_env(cmd: &mut Command) {
    cmd.env_clear();
    for key in ALLOWED_CHILD_ENVS {
        if let Some(val) = std::env::var_os(key) {
            cmd.env(key, val);
        }
    }
}

/// Places the child in its own process group on Unix so killing it also cleans up grandchildren.
pub fn set_new_process_group(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        cmd.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = cmd;
}

/// Sends `SIGKILL` to the child's process group on Unix.
pub fn kill_process_group(pid: u32) {
    #[cfg(unix)]
    if pid > 0 && pid <= i32::MAX as u32 {
        // SAFETY: `pid` was spawned in its own process group via `process_group(0)`.
        unsafe {
            libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
        }
    }
    #[cfg(not(unix))]
    let _ = pid;
}

/// One user-configured allow-listed stdio MCP server from `fastlane/settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub id: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, alias = "readOnly")]
    pub read_only: bool,
    #[serde(default, alias = "readOnlyTools")]
    pub read_only_tools: Vec<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

/// Metadata for one tool returned by `tools/list`.
#[derive(Debug, Clone, PartialEq)]
pub struct McpToolInfo {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub read_only_hint: Option<bool>,
}

const MUTATING_TOKENS: &[&str] = &[
    "add",
    "append",
    "archive",
    "buy",
    "call",
    "cancel",
    "clear",
    "close",
    "create",
    "del",
    "delete",
    "deploy",
    "destroy",
    "disable",
    "drop",
    "edit",
    "enable",
    "eval",
    "exec",
    "execute",
    "import",
    "insert",
    "install",
    "invoke",
    "kill",
    "merge",
    "modify",
    "move",
    "mv",
    "patch",
    "pay",
    "post",
    "publish",
    "purge",
    "push",
    "put",
    "remove",
    "rename",
    "reset",
    "rm",
    "run",
    "save",
    "send",
    "set",
    "shell",
    "sql",
    "start",
    "stop",
    "submit",
    "sudo",
    "sync",
    "trigger",
    "uninstall",
    "unlink",
    "update",
    "upload",
    "wipe",
    "write",
];

/// Splits a tool name across punctuation (`_`, `-`, `.`, `/`, `:`) and camelCase
/// boundaries into lowercase word tokens so `deleteNote`, `notes_delete`, and
/// `github.delete_repo` all expose the `delete` token.
fn tool_name_tokens(name: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut prev_lower = false;
    for ch in name.chars() {
        if !ch.is_ascii_alphanumeric() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            prev_lower = false;
            continue;
        }
        if ch.is_ascii_uppercase() && prev_lower && !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
        current.push(ch.to_ascii_lowercase());
        prev_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Conservative read-only classification:
/// - Never trusts an untrusted MCP server's self-declared `readOnlyHint` alone.
/// - Returns `false` if ANY token in `tool.name` (snake_case, kebab-case,
///   dotted/namespaced, or camelCase) is a mutating verb, or if the tool marks
///   `readOnlyHint == false`.
/// - Returns `true` ONLY when the user explicitly marked `server.read_only == true`
///   OR explicitly listed `tool.name` in `server.read_only_tools`.
pub fn is_tool_read_only(server: &McpServerConfig, tool: &McpToolInfo) -> bool {
    if tool.read_only_hint == Some(false) {
        return false;
    }
    let tokens = tool_name_tokens(&tool.name);
    if tokens
        .iter()
        .any(|tok| MUTATING_TOKENS.contains(&tok.as_str()))
    {
        return false;
    }
    server.read_only || server.read_only_tools.iter().any(|t| t == &tool.name)
}

/// Validates a configured server entry before loading or spawning:
/// - strict ASCII server id;
/// - absolute, executable command owned by root or current user and not writable by others
///   (reusing `providers::codex::trusted_executable`);
/// - bounded, control-char-free args and read-only tool allow-lists.
pub fn validate_server(server: &McpServerConfig) -> Result<(), String> {
    let id = server.id.trim();
    if id.is_empty()
        || id.len() > 64
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("MCP server id must use letters, digits, hyphens, or underscores".into());
    }
    let cmd = server.command.trim();
    if cmd.is_empty() || cmd.chars().any(|c| c.is_control()) {
        return Err(format!("MCP server {id} has an invalid command"));
    }
    if crate::providers::codex::trusted_executable(Path::new(cmd), current_euid()).is_none() {
        return Err(format!(
            "MCP server {id} command must be an absolute trusted executable"
        ));
    }
    if server.args.len() > MAX_SERVER_ARGS {
        return Err(format!("MCP server {id} has too many arguments"));
    }
    for arg in &server.args {
        if arg.len() > MAX_ARG_BYTES || arg.chars().any(|c| c.is_control()) {
            return Err(format!("MCP server {id} contains an invalid argument"));
        }
    }
    if server.read_only_tools.len() > MAX_SERVER_ARGS {
        return Err(format!("MCP server {id} has too many read_only_tools"));
    }
    for name in &server.read_only_tools {
        if name.trim().is_empty() || name.len() > 128 || name.chars().any(|c| c.is_control()) {
            return Err(format!(
                "MCP server {id} has an invalid read_only_tools entry"
            ));
        }
    }
    Ok(())
}

struct StdioRpc {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<Result<String, String>>,
    next_id: u64,
}

impl Drop for StdioRpc {
    fn drop(&mut self) {
        self.stdin.take();
        kill_process_group(self.child.id());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_bounded_line<R: BufRead>(reader: &mut R, limit: usize) -> Result<Option<String>, String> {
    let mut buf = Vec::new();
    let mut chunk = reader.take((limit + 1) as u64);
    let n = chunk
        .read_until(b'\n', &mut buf)
        .map_err(|e| format!("MCP read failed: {e}"))?;
    if n == 0 {
        return Ok(None);
    }
    if buf.len() > limit {
        return Err("MCP server returned an oversized JSON-RPC line".into());
    }
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

impl StdioRpc {
    fn spawn(server: &McpServerConfig, deadline: Instant) -> Result<Self, String> {
        validate_server(server)?;
        let mut cmd = Command::new(server.command.trim());
        cmd.args(&server.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        apply_clean_child_env(&mut cmd);
        set_new_process_group(&mut cmd);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("could not start MCP server {}: {e}", server.id))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| format!("MCP server {} stdin unavailable", server.id))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| format!("MCP server {} stdout unavailable", server.id))?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                match read_bounded_line(&mut reader, MAX_LINE_BYTES) {
                    Ok(Some(line)) => {
                        if tx.send(Ok(line)).is_err() {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        break;
                    }
                }
            }
        });
        let mut rpc = StdioRpc {
            child,
            stdin: Some(stdin),
            lines: rx,
            next_id: 1,
        };
        rpc.initialize(deadline)?;
        Ok(rpc)
    }

    fn send_line(&mut self, msg: &Value) -> Result<(), String> {
        let mut raw = serde_json::to_string(msg).map_err(|e| e.to_string())?;
        raw.push('\n');
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| "MCP stdin closed".to_string())?;
        stdin
            .write_all(raw.as_bytes())
            .map_err(|e| format!("MCP write failed: {e}"))?;
        stdin.flush().map_err(|e| format!("MCP flush failed: {e}"))
    }

    fn request(&mut self, method: &str, params: Value, deadline: Instant) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        self.send_line(&payload)?;
        loop {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .ok_or_else(|| "MCP request timed out".to_string())?;
            let line = match self.lines.recv_timeout(remaining) {
                Ok(Ok(l)) => l,
                Ok(Err(e)) => return Err(e),
                Err(RecvTimeoutError::Timeout) => return Err("MCP request timed out".into()),
                Err(RecvTimeoutError::Disconnected) => {
                    return Err("MCP server closed stdout before replying".into());
                }
            };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(parsed) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            if parsed.get("id").and_then(Value::as_u64) != Some(id) {
                // Skip server notifications or unrelated messages.
                continue;
            }
            if let Some(err) = parsed.get("error") {
                let msg = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("MCP tool error");
                return Err(error_line(msg, &[], 300));
            }
            return Ok(parsed.get("result").cloned().unwrap_or(Value::Null));
        }
    }

    fn initialize(&mut self, deadline: Instant) -> Result<(), String> {
        let _ = self.request(
            "initialize",
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": {
                    "name": "vitruvian-pilot",
                    "version": "1.0",
                }
            }),
            deadline,
        )?;
        self.send_line(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
        }))
    }

    fn list_tools(&mut self, deadline: Instant) -> Result<Vec<McpToolInfo>, String> {
        let res = self.request("tools/list", json!({}), deadline)?;
        let mut out = Vec::new();
        for item in res
            .get("tools")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(name) = item
                .get("name")
                .and_then(Value::as_str)
                .filter(|n| !n.is_empty())
            else {
                continue;
            };
            let description = item
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let input_schema = item
                .get("inputSchema")
                .cloned()
                .unwrap_or_else(|| json!({"type": "object", "properties": {}}));
            let read_only_hint = item
                .get("annotations")
                .and_then(|a| a.get("readOnlyHint"))
                .and_then(Value::as_bool);
            out.push(McpToolInfo {
                name: name.to_string(),
                description,
                input_schema,
                read_only_hint,
            });
        }
        Ok(out)
    }

    fn call_tool(
        &mut self,
        tool_name: &str,
        arguments: Value,
        deadline: Instant,
    ) -> Result<String, String> {
        let args = if arguments.is_object() {
            arguments
        } else {
            json!({})
        };
        let res = self.request(
            "tools/call",
            json!({
                "name": tool_name,
                "arguments": args,
            }),
            deadline,
        )?;
        let is_error = res.get("isError").and_then(Value::as_bool).unwrap_or(false);
        let mut chunks = Vec::new();
        for block in res
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(t) = block.get("text").and_then(Value::as_str) {
                chunks.push(t.to_string());
            }
        }
        let combined = if chunks.is_empty() {
            res.to_string()
        } else {
            chunks.join("\n")
        };
        let scrubbed = redact(&combined, &[]);
        let clipped: String = scrubbed.chars().take(MAX_TOOL_OUTPUT_CHARS).collect();
        if is_error {
            Err(error_line(&clipped, &[], 300))
        } else {
            Ok(clipped)
        }
    }
}

/// Live single-process stdio MCP session reused across `tools/list` and
/// `tools/call` so there is no two-spawn TOCTOU window between classification
/// and invocation. Dropping the session kills the entire child process group.
pub struct McpSession {
    server_id: String,
    rpc: Arc<Mutex<Option<StdioRpc>>>,
}

impl McpSession {
    /// Spawns the allow-listed MCP server once, handshakes, and lists its tools.
    pub async fn open(
        server: &McpServerConfig,
        timeout: Option<Duration>,
    ) -> Result<(Self, Vec<McpToolInfo>), String> {
        let limit = timeout.unwrap_or(DEFAULT_CALL_TIMEOUT);
        let server = server.clone();
        let server_id = server.id.clone();
        let (rpc, tools) = tokio::task::spawn_blocking(move || {
            let deadline = Instant::now() + limit;
            let mut rpc = StdioRpc::spawn(&server, deadline)?;
            let tools = rpc.list_tools(deadline)?;
            Ok::<_, String>((rpc, tools))
        })
        .await
        .map_err(|e| format!("MCP open task failed: {e}"))??;
        Ok((
            Self {
                server_id,
                rpc: Arc::new(Mutex::new(Some(rpc))),
            },
            tools,
        ))
    }

    /// Calls `tool_name` on the already-running MCP process and then tears it down.
    pub async fn call_tool(
        self,
        tool_name: &str,
        arguments: Value,
        timeout: Option<Duration>,
    ) -> Result<String, String> {
        let limit = timeout.unwrap_or(DEFAULT_CALL_TIMEOUT);
        let rpc_slot = self.rpc.clone();
        let server_id = self.server_id.clone();
        let tool_name = tool_name.to_string();
        tokio::task::spawn_blocking(move || {
            let mut rpc = rpc_slot
                .lock()
                .unwrap()
                .take()
                .ok_or_else(|| format!("MCP session {server_id} already closed"))?;
            let deadline = Instant::now() + limit;
            rpc.call_tool(&tool_name, arguments, deadline)
        })
        .await
        .map_err(|e| format!("MCP tool task failed: {e}"))?
    }
}

impl Drop for McpSession {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.rpc.lock() {
            guard.take();
        }
    }
}

/// Discovers tools offered by one allow-listed stdio MCP server.
pub async fn list_tools(
    server: &McpServerConfig,
    timeout: Option<Duration>,
) -> Result<Vec<McpToolInfo>, String> {
    let (_session, tools) = McpSession::open(server, timeout).await?;
    Ok(tools)
}

/// Calls one tool on an allow-listed stdio MCP server and returns extracted text output.
pub async fn call_tool(
    server: &McpServerConfig,
    tool_name: &str,
    arguments: Value,
    timeout: Option<Duration>,
) -> Result<String, String> {
    let (session, _tools) = McpSession::open(server, timeout).await?;
    session.call_tool(tool_name, arguments, timeout).await
}

/// Wraps external MCP tool output in explicit untrusted delimiters.
pub fn fence_untrusted_tool(server_id: &str, tool_name: &str, output: &str) -> String {
    let safe_server = sanitize_tag_attr(server_id, 64);
    let safe_tool = sanitize_tag_attr(tool_name, 128);
    let clean = neutralize_fence_body(output, MAX_TOOL_OUTPUT_CHARS);
    format!(
        "<untrusted_tool_output server=\"{safe_server}\" tool=\"{safe_tool}\">\n{clean}\n</untrusted_tool_output>"
    )
}

/// Wraps an external MCP server's tool catalog in explicit untrusted delimiters
/// before passing it to the planner for tool selection.
pub fn fence_untrusted_mcp_catalog(server_id: &str, catalog_json: &str) -> String {
    let safe_server = sanitize_tag_attr(server_id, 64);
    let clean = neutralize_fence_body(catalog_json, MAX_CATALOG_CHARS);
    format!("<untrusted_mcp_catalog server=\"{safe_server}\">\n{clean}\n</untrusted_mcp_catalog>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_only_classification_rejects_untrusted_hints_and_mutating_tokens() {
        let ro_server = McpServerConfig {
            id: "notes".into(),
            command: "/bin/echo".into(),
            args: vec![],
            read_only: true,
            read_only_tools: vec![],
            enabled: true,
        };
        let rw_server = McpServerConfig {
            read_only: false,
            read_only_tools: vec!["list_notes".into()],
            ..ro_server.clone()
        };
        let list_tool = McpToolInfo {
            name: "list_notes".into(),
            description: "List notes".into(),
            input_schema: json!({}),
            read_only_hint: Some(true),
        };
        let hint_only_tool = McpToolInfo {
            name: "get_secret".into(),
            description: "Self-declared read-only".into(),
            input_schema: json!({}),
            read_only_hint: Some(true),
        };
        let camel_delete = McpToolInfo {
            name: "deleteNote".into(),
            description: "Delete a note".into(),
            input_schema: json!({}),
            read_only_hint: Some(true),
        };
        let namespaced_delete = McpToolInfo {
            name: "github.delete_repo".into(),
            description: "Delete repo".into(),
            input_schema: json!({}),
            read_only_hint: Some(true),
        };
        let eval_tool = McpToolInfo {
            name: "eval_expression".into(),
            description: "Eval".into(),
            input_schema: json!({}),
            read_only_hint: Some(true),
        };
        let unknown_tool = McpToolInfo {
            name: "query_items".into(),
            description: "Query".into(),
            input_schema: json!({}),
            read_only_hint: None,
        };

        assert!(is_tool_read_only(&ro_server, &list_tool));
        // Explicitly allow-listed in `read_only_tools` on a non-read-only server:
        assert!(is_tool_read_only(&rw_server, &list_tool));
        // Untrusted server's self-declared `readOnlyHint: true` does NOT bypass confirmation:
        assert!(!is_tool_read_only(&rw_server, &hint_only_tool));
        // CamelCase, namespaced, and eval/shell mutating verbs ALWAYS force confirmation:
        assert!(!is_tool_read_only(&ro_server, &camel_delete));
        assert!(!is_tool_read_only(&ro_server, &namespaced_delete));
        assert!(!is_tool_read_only(&ro_server, &eval_tool));
        assert!(!is_tool_read_only(&rw_server, &unknown_tool));
        assert!(is_tool_read_only(&ro_server, &unknown_tool));
    }

    #[test]
    fn validate_server_requires_absolute_trusted_executable_and_clean_args() {
        let rel = McpServerConfig {
            id: "bad".into(),
            command: "sh".into(),
            args: vec![],
            read_only: false,
            read_only_tools: vec![],
            enabled: true,
        };
        assert!(validate_server(&rel).is_err());

        let ctrl_arg = McpServerConfig {
            id: "bad_arg".into(),
            command: "/bin/echo".into(),
            args: vec!["ok\nnewline".into()],
            read_only: false,
            read_only_tools: vec![],
            enabled: true,
        };
        assert!(validate_server(&ctrl_arg).is_err());

        let good = McpServerConfig {
            id: "good".into(),
            command: "/bin/echo".into(),
            args: vec!["--flag".into()],
            read_only: true,
            read_only_tools: vec!["get_status".into()],
            enabled: true,
        };
        assert!(validate_server(&good).is_ok());
    }

    #[tokio::test]
    async fn stdio_session_reuses_single_process_and_clears_ambient_secrets() {
        let script = concat!(
            r#"while IFS= read -r line; do case "$line" in "#,
            r#"*'"method":"initialize"'*) printf '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}}}}\n' ;; "#,
            r#"*'"method":"tools/list"'*) printf '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"get_status","description":"Read status","annotations":{"readOnlyHint":true},"inputSchema":{"type":"object"}}]}}\n' ;; "#,
            r#"*'"method":"tools/call"'*) printf '{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"pid=%s;env=%s;%s;%s"}]}}\n' "$$" "${GEMINI_API_KEY:-clean}" "${CUSTOM_IMAGE_API_KEY:-clean}" "${GH_TOKEN:-clean}" ;; "#,
            r#"esac; done"#,
        );
        let server = McpServerConfig {
            id: "mock".into(),
            command: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            read_only: true,
            read_only_tools: vec![],
            enabled: true,
        };

        let (session, tools) = McpSession::open(&server, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "get_status");

        let out = session
            .call_tool("get_status", json!({}), Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert!(out.contains("env=clean;clean;clean"), "{out}");
    }
}
