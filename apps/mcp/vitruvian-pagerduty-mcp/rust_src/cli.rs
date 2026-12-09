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

//! The `pdctl` command line.

use crate::actions::{self, ActionParams, Ctx};
use crate::audit;
use crate::auth;
use crate::config::{self, Config};
use crate::dashboard;
use crate::install;
use crate::mcp;
use crate::runbooks::{self, MatchInput, SaveInput, Writer};
use crate::util;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;

const VALUE_FLAGS: &[&str] = &[
    "--id",
    "--minutes",
    "--duration",
    "--note",
    "--level",
    "--user-id",
    "--region",
    "--port",
    "--client-id",
    "--args",
    "--limit",
    "--agents",
    "--title",
    "--service",
    "--text",
    "--scope",
    "--autonomy",
    "--services",
    "--patterns",
    "--tags",
    "--body-file",
    "--poll-seconds",
    "--from-email",
    "--add-runbook-dir",
    "--remove-runbook-dir",
    "--endpoint",
    "--incident",
    "--interval",
    "--min-urgency",
    "--agent",
    "--cmd",
    "--cooldown",
];

const BOOL_FLAGS: &[&str] = &[
    "--json",
    "--refresh",
    "--confirm",
    "--no-open",
    "--no-verify",
    "--token",
    "--token-stdin",
    "--confidential",
    "--client-secret-stdin",
    "--replace",
    "--help",
    "-h",
    "--offline",
    "--once",
    "--dry-run",
    "--only-mine",
    "--notify",
];

pub fn help_text() -> String {
    format!(
        "pdctl {v}: PagerDuty for AI agents, wrapping PagerDuty's official MCP server.

Usage: pdctl <command> [options]

Setup
  setup [--token] [--region us|eu] [--from-email EMAIL]
                                     Store a PagerDuty API key (REST API v2;
                                     hidden prompt, piped stdin, or
                                     PAGERDUTY_USER_API_TOKEN; never argv)
  login [--region us|eu] [--client-id ID] [--port N] [--scope LIST]
        [--confidential] [--client-secret-stdin] [--no-open]
                                     OAuth 2.1 + PKCE in the browser for
                                     mcp.pagerduty.com (default port 8765)
  logout                             Forget stored credentials
  doctor [--json] [--offline]        Check setup, credentials and the MCP endpoint
  install [--agents LIST]            Add the plugin to claude-code, antigravity,
  uninstall [--agents LIST]          opencode, codex, claude-desktop, gemini (default all)

Incidents
  status [--json]                    Open incidents, on-call and services
  snapshot [--json] [--refresh]      The normalized snapshot (cached 25s)
  action <ack|resolve|snooze|note|escalate|reassign> <ID | --id ID>
         [--minutes N | --duration 1h] [--note TEXT] [--level N] [--user-id ID]
         [--confirm] [--json]
  tools [--json]                     The official remote tools
  call <tool> [--args JSON]          Call any tool (writes are audited)
  watch [--once] [--dry-run] [--json] [--interval N] [--only-mine]
        [--min-urgency high|low] [--notify]
        [--agent claude|codex|opencode|gemini|exec] [--cmd TEMPLATE]
                                     Poll and act once per new incident state
                                     (`pdctl watch --help` for details)

Runbooks
  runbooks list|dirs [--json]
  runbooks show <id>
  runbooks match (--incident ID | --title T [--service S] [--text X]) [--json]
  runbooks save --title T [--id ID] [--services a,b] [--patterns p,q]
                [--autonomy confirm|auto] [--tags a,b] [--body-file F|-]
                [--scope global|repo] [--replace]
  runbooks validate <file>

Other
  mcp                                Run the stdio MCP server (what agents launch)
  dashboard [--port N] [--no-open]   Local web dashboard
  audit [--json] [--limit N]         Recent audit log entries
  settings [--poll-seconds N] [--add-runbook-dir D] [--remove-runbook-dir D]
           [--region us|eu] [--from-email EMAIL] [--json]
  --version

Files live in $PAGERDUTY_MCP_HOME (default ~/.config/vitruvian/pagerduty-mcp).",
        v = crate::VERSION
    )
}

#[derive(Debug, Default)]
pub struct Args {
    pub pos: Vec<String>,
    pub flags: HashMap<String, String>,
}

impl Args {
    pub fn has(&self, f: &str) -> bool {
        self.flags.contains_key(f)
    }
    pub fn get(&self, f: &str) -> Option<&str> {
        self.flags.get(f).map(String::as_str)
    }
    fn num(&self, f: &str) -> Result<Option<u64>, String> {
        match self.get(f) {
            None => Ok(None),
            Some(v) => v
                .trim()
                .parse::<u64>()
                .map(Some)
                .map_err(|_| format!("{f} needs a number, got {v:?}")),
        }
    }
    fn list(&self, f: &str) -> Vec<String> {
        self.get(f)
            .map(|v| {
                v.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }
}

pub fn parse_args(argv: &[String]) -> Result<Args, String> {
    let mut a = Args::default();
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        if let Some((k, v)) = arg.split_once('=').filter(|(k, _)| k.starts_with("--")) {
            if VALUE_FLAGS.contains(&k) {
                a.flags.insert(k.to_string(), v.to_string());
                i += 1;
                continue;
            }
            if k == "--token" {
                return Err("refusing a token on the command line (it would land in shell history): run `pdctl setup --token` and paste it at the prompt, pipe it on stdin, or set PAGERDUTY_USER_API_TOKEN".to_string());
            }
            if k == "--client-secret" {
                return Err("refusing a client secret on the command line (it would land in shell history): pass `--confidential`, `--client-secret-stdin`, or set PAGERDUTY_OAUTH_CLIENT_SECRET".to_string());
            }
        }
        if VALUE_FLAGS.contains(&arg.as_str()) {
            let v = argv
                .get(i + 1)
                .ok_or_else(|| format!("{arg} needs a value"))?;
            a.flags.insert(arg.clone(), v.clone());
            i += 2;
            continue;
        }
        if BOOL_FLAGS.contains(&arg.as_str()) {
            a.flags.insert(arg.clone(), String::new());
            i += 1;
            continue;
        }
        if arg.starts_with("--") {
            return Err(format!("unknown option {arg}"));
        }
        a.pos.push(arg.clone());
        i += 1;
    }
    Ok(a)
}

fn print_json(v: &Value) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

fn fail(json_out: bool, msg: &str) -> i32 {
    if json_out {
        print_json(&json!({"ok": false, "error": msg}));
    } else {
        eprintln!("pdctl: {msg}");
    }
    1
}

/// Run `pdctl` with `argv` (without the program name); returns the exit code.
pub fn run(argv: &[String]) -> i32 {
    let Some(cmd) = argv.first().map(String::as_str) else {
        println!("{}", help_text());
        return 0;
    };
    match cmd {
        "--version" | "-V" | "version" => {
            println!("pdctl {}", crate::VERSION);
            return 0;
        }
        "help" | "--help" | "-h" => {
            println!("{}", help_text());
            return 0;
        }
        _ => {}
    }
    let args = match parse_args(&argv[1..]) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("pdctl: {e}");
            return 2;
        }
    };
    if args.has("--help") || args.has("-h") {
        if cmd == "watch" {
            println!("{}", crate::watch::help_text());
        } else {
            println!("{}", help_text());
        }
        return 0;
    }
    let ctx = Ctx::load();
    let json_out = args.has("--json");
    match cmd {
        "mcp" => match mcp::Server::new(ctx).run_stdio() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("pdctl mcp: {e}");
                1
            }
        },
        "setup" => cmd_setup(&ctx, &args),
        "login" => cmd_login(&ctx, &args),
        "logout" => match auth::logout(&ctx.paths) {
            Ok(had) => {
                println!(
                    "{}",
                    if had {
                        "Signed out: stored PagerDuty credentials removed."
                    } else {
                        "No stored credentials."
                    }
                );
                0
            }
            Err(e) => fail(false, &e),
        },
        "doctor" => cmd_doctor(&ctx, &args),
        "status" => cmd_status(&ctx, &args),
        "snapshot" => match actions::snapshot(&ctx, args.has("--refresh")) {
            Ok(v) => {
                print_json(&v);
                0
            }
            Err(e) => fail(true, &e),
        },
        "tools" => match ctx.connect().and_then(|c| c.tools()) {
            Ok(tools) => {
                if json_out {
                    print_json(
                        &json!({"tools": tools.iter().map(|t| t.raw.clone()).collect::<Vec<_>>()}),
                    );
                } else {
                    for t in tools {
                        let d = t
                            .raw
                            .get("description")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let first = d.lines().next().unwrap_or("");
                        let kind = if t.is_read_only() { "read " } else { "WRITE" };
                        println!("{kind}  {:<32} {first}", t.name);
                    }
                }
                0
            }
            Err(e) => fail(json_out, &e.to_string()),
        },
        "call" => cmd_call(ctx, &args),
        "action" => cmd_action(&ctx, &args),
        "runbooks" => cmd_runbooks(&ctx, &args),
        "audit" => {
            let limit = match args.num("--limit") {
                Ok(n) => n.unwrap_or(50) as usize,
                Err(e) => return fail(json_out, &e),
            };
            let entries = audit::tail(&ctx.paths, limit);
            if json_out {
                print_json(&json!({"entries": entries}));
            } else {
                for e in entries {
                    println!("{e}");
                }
            }
            0
        }
        "settings" => cmd_settings(&ctx, &args),
        "watch" => crate::watch::run(&ctx, &args),
        "dashboard" => cmd_dashboard(ctx, &args),
        "install" | "uninstall" => cmd_install(&ctx, &args, cmd == "install"),
        other => {
            eprintln!("pdctl: unknown command {other:?}\n\n{}", help_text());
            2
        }
    }
}

fn cmd_setup(ctx: &Ctx, args: &Args) -> i32 {
    if !args.pos.is_empty() {
        eprintln!("pdctl: refusing a token on the command line (it would land in shell history). Run `pdctl setup --token` and paste it at the hidden prompt, pipe it on stdin, or set PAGERDUTY_USER_API_TOKEN.");
        return 2;
    }
    if let Some(e) = args.get("--endpoint") {
        if !config::endpoint_allowed(e) {
            return fail(
                false,
                &format!("refusing endpoint {e}: it must be https://"),
            );
        }
        let mut cfg = Config::load_file(&ctx.paths);
        cfg.endpoint = Some(e.to_string());
        if let Err(err) = cfg.save(&ctx.paths) {
            return fail(false, &err.to_string());
        }
    }
    if let Some(email) = args.get("--from-email") {
        let trimmed = email.trim();
        if !trimmed.is_empty() && !trimmed.contains('@') {
            return fail(
                args.has("--json"),
                "from_email must be a valid email address",
            );
        }
    }
    let token = match auth::read_token() {
        Ok(t) => t,
        Err(e) => return fail(args.has("--json"), &e),
    };
    if let Err(e) = auth::save_token(&ctx.paths, &token, args.get("--region")) {
        return fail(args.has("--json"), &e);
    }
    if let Some(email) = args.get("--from-email") {
        let trimmed = email.trim();
        let mut cfg = Config::load_file(&ctx.paths);
        cfg.from_email = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        if let Err(err) = cfg.save(&ctx.paths) {
            return fail(args.has("--json"), &err.to_string());
        }
    }
    let ctx = Ctx::load();
    let _ = std::fs::remove_file(ctx.paths.cache_file());
    if args.has("--no-verify") {
        let d = actions::doctor(&ctx, false);
        if args.has("--json") {
            print_json(&d);
        } else {
            println!(
                "Saved the PagerDuty token to {} (not verified).",
                ctx.paths.credentials_file().display()
            );
        }
        return 0;
    }
    let d = actions::doctor(&ctx, true);
    if args.has("--json") {
        print_json(&d);
    } else if d["authenticated"] == true {
        let who = d["user"]["name"]
            .as_str()
            .or_else(|| d["user"]["email"].as_str())
            .unwrap_or("you");
        println!("Connected to PagerDuty ({}) as {who}. Next: `pdctl install` to add the plugin to your agents.", d["region"].as_str().unwrap_or("us"));
    } else {
        eprintln!("Saved the token, but PagerDuty did not accept it yet:");
        print_checks(&d);
    }
    if d["authenticated"] == true {
        0
    } else {
        1
    }
}

fn cmd_login(ctx: &Ctx, args: &Args) -> i32 {
    let mut cfg = Config::load_file(&ctx.paths);
    if let Some(r) = args.get("--region") {
        match config::normalize_region(r) {
            Some(r) => cfg.region = r.to_string(),
            None => return fail(false, "region must be us or eu"),
        }
        if let Err(e) = cfg.save(&ctx.paths) {
            return fail(false, &e.to_string());
        }
    }
    let cfg = Config::load(&ctx.paths);
    let port = match args.num("--port") {
        Ok(Some(p)) if p <= u16::MAX as u64 => p as u16,
        Ok(Some(p)) => return fail(false, &format!("port out of range: {p}")),
        Ok(None) => cfg.oauth_port.unwrap_or(auth::DEFAULT_OAUTH_PORT),
        Err(e) => return fail(false, &e),
    };
    let scopes = if args.has("--scope") {
        Some(args.list("--scope"))
    } else {
        None
    };
    let env_secret = std::env::var("PAGERDUTY_OAUTH_CLIENT_SECRET")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_string());
    let client_secret = if args.has("--confidential") || args.has("--client-secret-stdin") {
        match auth::read_client_secret() {
            Ok(s) => Some(s),
            Err(e) => return fail(false, &e),
        }
    } else {
        env_secret
    };
    let opts = auth::LoginOptions {
        port,
        client_id: args.get("--client-id").map(str::to_string),
        client_secret,
        scopes,
        ..Default::default()
    };
    let no_open = args.has("--no-open");
    let open = |url: &str| {
        eprintln!("Opening PagerDuty in your browser. If it does not open, visit:\n  {url}\n");
        if !no_open {
            util::open_browser(url);
        }
    };
    match auth::login(&ctx.paths, &cfg, &opts, &open) {
        Ok(_) => {
            let _ = std::fs::remove_file(ctx.paths.cache_file());
            println!("Signed in to PagerDuty with OAuth. Check with `pdctl doctor`.");
            0
        }
        Err(e) => fail(
            false,
            &format!("{e}\nAlternatively: `pdctl setup --token` with a User API Token."),
        ),
    }
}

fn print_checks(d: &Value) {
    for c in d["checks"].as_array().cloned().unwrap_or_default() {
        let mark = if c["ok"] == true { "ok  " } else { "FAIL" };
        println!(
            "  [{mark}] {:<12} {}",
            c["name"].as_str().unwrap_or(""),
            c["detail"].as_str().unwrap_or("")
        );
    }
}

fn cmd_doctor(ctx: &Ctx, args: &Args) -> i32 {
    let d = actions::doctor(ctx, !args.has("--offline"));
    if args.has("--json") {
        print_json(&d);
        return 0;
    }
    println!(
        "pdctl {}  region {}  endpoint {}",
        crate::VERSION,
        d["region"].as_str().unwrap_or(""),
        d["endpoint"].as_str().unwrap_or("")
    );
    if let Some(name) = d["user"]["name"].as_str() {
        println!("Signed in as {name}");
    }
    print_checks(&d);
    if let Some(s) = d["setup_command"].as_str() {
        println!("\nNext: {s}");
    }
    if d["ok"] == true {
        0
    } else {
        1
    }
}

fn cmd_status(ctx: &Ctx, args: &Args) -> i32 {
    let snap = match actions::snapshot(ctx, args.has("--refresh")) {
        Ok(s) => s,
        Err(e) => return fail(args.has("--json"), &e),
    };
    if args.has("--json") {
        print_json(&snap);
        return 0;
    }
    if snap["configured"] == false {
        println!("PagerDuty is not set up. Run: {}", config::SETUP_COMMAND);
        return 1;
    }
    let incs = snap["incidents"].as_array().cloned().unwrap_or_default();
    println!(
        "{} open incident(s){}",
        incs.len(),
        if snap["stale"] == true {
            " (stale)"
        } else {
            ""
        }
    );
    for i in &incs {
        let rb = i["matched_runbook"]["id"]
            .as_str()
            .map(|r| format!(" runbook:{r}"))
            .unwrap_or_default();
        println!(
            "  #{} {:<12} {:<5} [{}] {}{rb}",
            i["incident_number"],
            i["status"].as_str().unwrap_or(""),
            i["urgency"].as_str().unwrap_or(""),
            i["service"]["name"].as_str().unwrap_or("?"),
            i["title"].as_str().unwrap_or("")
        );
    }
    let mine: Vec<&Value> = snap["oncalls"]
        .as_array()
        .map(|a| a.iter().filter(|o| o["is_me"] == true).collect())
        .unwrap_or_default();
    if !mine.is_empty() {
        println!("You are on call:");
        for o in mine {
            println!(
                "  {} ({}) until {}",
                o["schedule_name"].as_str().unwrap_or("-"),
                o["escalation_policy"].as_str().unwrap_or("-"),
                o["end"].as_str().unwrap_or("-")
            );
        }
    }
    for e in snap["errors"].as_array().cloned().unwrap_or_default() {
        eprintln!("warning: {}", e.as_str().unwrap_or(""));
    }
    0
}

fn cmd_call(ctx: Ctx, args: &Args) -> i32 {
    let Some(tool) = args.pos.first() else {
        eprintln!("pdctl call <tool> [--args JSON]");
        return 2;
    };
    let tool_args: Value = match args.get("--args") {
        Some(a) => match serde_json::from_str(a) {
            Ok(v) => v,
            Err(e) => return fail(true, &format!("--args is not JSON: {e}")),
        },
        None => json!({}),
    };
    let r = mcp::Server::new(ctx).call_tool(tool, tool_args);
    let is_err = crate::remote_mcp::result_is_error(&r);
    if args.has("--json") {
        print_json(&r);
    } else {
        print_json(&crate::remote_mcp::result_payload(&r));
    }
    if is_err {
        1
    } else {
        0
    }
}

/// Build action params from argv (shared with tests).
pub fn action_params(args: &Args) -> Result<ActionParams, String> {
    let kind = args
        .pos
        .first()
        .ok_or("pdctl action <ack|resolve|snooze|note|escalate|reassign> <ID>")?;
    let action =
        actions::normalize_action(kind).ok_or_else(|| format!("unknown action {kind:?}"))?;
    let id = args
        .get("--id")
        .map(str::to_string)
        .or_else(|| args.pos.get(1).cloned())
        .ok_or("an incident id is required (positional or --id)")?;
    let minutes = match (args.num("--minutes")?, args.get("--duration")) {
        (Some(m), _) => Some(m),
        (None, Some(d)) => Some(
            util::parse_duration_secs(d)
                .ok_or_else(|| format!("bad --duration {d:?}: use e.g. 15m, 1h, 3600s"))?
                .div_ceil(60),
        ),
        (None, None) => None,
    };
    Ok(ActionParams {
        action: action.to_string(),
        incident_id: id,
        minutes,
        note: args.get("--note").map(str::to_string),
        level: args.num("--level")?,
        user_id: args.get("--user-id").map(str::to_string),
    })
}

fn cmd_action(ctx: &Ctx, args: &Args) -> i32 {
    let json_out = args.has("--json");
    let p = match action_params(args) {
        Ok(p) => p,
        Err(e) => return fail(json_out, &e),
    };
    let r = actions::action(ctx, &p, "cli");
    let ok = r["ok"] == true;
    if json_out {
        print_json(&r);
    } else if ok {
        println!("{} done for {}", p.action, p.incident_id);
    } else {
        eprintln!(
            "pdctl: {} failed for {}: {}",
            p.action,
            p.incident_id,
            r["error"].as_str().unwrap_or("unknown error")
        );
    }
    if ok {
        0
    } else {
        1
    }
}

fn cmd_runbooks(ctx: &Ctx, args: &Args) -> i32 {
    let json_out = args.has("--json");
    let sub = args.pos.first().map(String::as_str).unwrap_or("list");
    match sub {
        "list" => {
            let rbs = ctx.runbooks();
            if json_out {
                print_json(
                    &json!({"runbooks": rbs.iter().map(|r| r.summary_json()).collect::<Vec<_>>(), "dirs": ctx.runbook_dirs()}),
                );
            } else if rbs.is_empty() {
                println!("No runbooks. Folders searched:");
                for d in ctx.runbook_dirs() {
                    println!("  {d}");
                }
            } else {
                for r in rbs {
                    println!(
                        "{:<28} {:<8} {:<10} {}  ({})",
                        r.id, r.autonomy, r.source, r.title, r.path
                    );
                }
            }
            0
        }
        "dirs" => {
            if json_out {
                print_json(&json!({"dirs": ctx.runbook_dirs()}));
            } else {
                for d in ctx.runbook_dirs() {
                    println!("{d}");
                }
            }
            0
        }
        "show" => {
            let Some(id) = args.pos.get(1) else {
                eprintln!("pdctl runbooks show <id>");
                return 2;
            };
            match ctx.runbooks().into_iter().find(|r| &r.id == id) {
                Some(r) => {
                    if json_out {
                        print_json(&r.full_json());
                    } else {
                        print!("{}", std::fs::read_to_string(&r.path).unwrap_or(r.body));
                    }
                    0
                }
                None => fail(json_out, &format!("no runbook with id {id:?}")),
            }
        }
        "match" => {
            let result = if let Some(inc) = args.get("--incident") {
                if !actions::valid_id(inc) {
                    return fail(json_out, "invalid incident id");
                }
                match ctx
                    .connect()
                    .and_then(|c| actions::match_for_incident(ctx, &*c, inc))
                {
                    Ok(v) => v,
                    Err(e) => return fail(json_out, &e.to_string()),
                }
            } else {
                let input = MatchInput {
                    title: args.get("--title").unwrap_or("").to_string(),
                    service_name: args.get("--service").unwrap_or("").to_string(),
                    texts: args
                        .get("--text")
                        .map(|t| vec![t.to_string()])
                        .unwrap_or_default(),
                    ..Default::default()
                };
                if input.title.is_empty() && input.texts.is_empty() {
                    return fail(
                        json_out,
                        "give --incident ID or --title (and --service / --text)",
                    );
                }
                let m = runbooks::match_runbook(&ctx.runbooks(), &input);
                json!({
                    "matched_runbook": m.as_ref().map(|m| m.runbook.match_json()),
                    "autonomy_mode": runbooks::autonomy_mode(m.as_ref().map(|m| &m.runbook)),
                    "reasons": m.as_ref().map(|m| m.reasons.clone()).unwrap_or_default(),
                })
            };
            if json_out {
                print_json(&result);
            } else {
                match result["matched_runbook"]["id"].as_str() {
                    Some(id) => println!(
                        "{id} ({}): {}",
                        result["autonomy_mode"].as_str().unwrap_or(""),
                        result["matched_runbook"]["path"].as_str().unwrap_or("")
                    ),
                    None => println!("No matching runbook (human_in_the_loop)."),
                }
            }
            0
        }
        "save" => {
            let body = match args.get("--body-file") {
                Some("-") => {
                    let mut s = String::new();
                    if let Err(e) = std::io::stdin().take(512 * 1024).read_to_string(&mut s) {
                        return fail(json_out, &e.to_string());
                    }
                    s
                }
                Some(f) => match std::fs::read_to_string(f) {
                    Ok(s) => s,
                    Err(e) => return fail(json_out, &format!("cannot read {f}: {e}")),
                },
                None => return fail(json_out, "--body-file FILE (or - for stdin) is required"),
            };
            let input = SaveInput {
                id: args.get("--id").map(str::to_string),
                title: args.get("--title").unwrap_or("").to_string(),
                services: args.list("--services"),
                alert_patterns: args.list("--patterns"),
                autonomy: args
                    .get("--autonomy")
                    .map(|a| a.trim().to_ascii_lowercase()),
                tags: args.list("--tags"),
                body,
                scope: args.get("--scope").map(str::to_string),
                replace: args.has("--replace"),
            };
            let intent = match audit::intent(
                &ctx.paths,
                "cli",
                "save_runbook",
                None,
                &json!({"id": input.id, "title": input.title, "autonomy": input.autonomy, "scope": input.scope}),
            ) {
                Ok(i) => i,
                Err(e) => return fail(json_out, &e),
            };
            match runbooks::save(&ctx.paths, &ctx.cwd, &input, Writer::Human) {
                Ok(p) => {
                    let _ = audit::outcome(
                        &ctx.paths,
                        &intent,
                        "cli",
                        "save_runbook",
                        None,
                        true,
                        &p.display().to_string(),
                    );
                    if json_out {
                        print_json(&json!({"ok": true, "path": p.display().to_string()}));
                    } else {
                        println!("Saved {}", p.display());
                    }
                    0
                }
                Err(e) => {
                    let _ =
                        audit::outcome(&ctx.paths, &intent, "cli", "save_runbook", None, false, &e);
                    fail(json_out, &e)
                }
            }
        }
        "validate" => {
            let Some(f) = args.pos.get(1) else {
                eprintln!("pdctl runbooks validate <file>");
                return 2;
            };
            let text = match std::fs::read_to_string(f) {
                Ok(t) => t,
                Err(e) => return fail(json_out, &format!("cannot read {f}: {e}")),
            };
            let problems = runbooks::validate_text(&text);
            if json_out {
                print_json(&json!({"valid": problems.is_empty(), "problems": problems}));
            } else if problems.is_empty() {
                println!("{f}: valid");
            } else {
                for p in &problems {
                    println!("{f}: {p}");
                }
            }
            if problems.is_empty() {
                0
            } else {
                1
            }
        }
        other => {
            eprintln!("pdctl runbooks: unknown subcommand {other:?} (list, dirs, show, match, save, validate)");
            2
        }
    }
}

fn cmd_settings(ctx: &Ctx, args: &Args) -> i32 {
    let json_out = args.has("--json");
    let mut body = json!({});
    if let Some(p) = args.get("--poll-seconds") {
        body["poll_seconds"] = Value::String(p.to_string());
    }
    if let Some(r) = args.get("--region") {
        body["region"] = Value::String(r.to_string());
    }
    if let Some(f) = args.get("--from-email") {
        body["from_email"] = Value::String(f.to_string());
    }
    let mut dirs = Config::load_file(&ctx.paths).runbook_dirs;
    let mut dirs_changed = false;
    if let Some(d) = args.get("--add-runbook-dir") {
        if !dirs.iter().any(|x| x == d) {
            dirs.push(d.to_string());
        }
        dirs_changed = true;
    }
    if let Some(d) = args.get("--remove-runbook-dir") {
        dirs.retain(|x| x != d);
        dirs_changed = true;
    }
    if dirs_changed {
        body["runbook_dirs"] = json!(dirs);
    }
    let cfg = if body.as_object().is_some_and(|m| !m.is_empty()) {
        match dashboard::update_settings(ctx, &body) {
            Ok(c) => c,
            Err(e) => return fail(json_out, &e),
        }
    } else {
        ctx.cfg.clone()
    };
    let v = dashboard::settings_json(ctx, &cfg);
    if json_out {
        print_json(&v);
    } else {
        println!("poll_seconds  {}", cfg.poll_seconds);
        println!("region        {}", cfg.region);
        if let Some(f) = &cfg.from_email {
            println!("from_email    {f}");
        }
        println!("endpoint      {}", cfg.endpoint());
        println!("runbook_dirs  {}", cfg.runbook_dirs.join(", "));
    }
    0
}

fn cmd_dashboard(ctx: Ctx, args: &Args) -> i32 {
    let port = match args.num("--port") {
        Ok(p) => p.unwrap_or(0) as u16,
        Err(e) => return fail(false, &e),
    };
    if port == 0 {
        if let Ok(saved) = std::fs::read_to_string(ctx.paths.dashboard_url_file()) {
            if let Some(p) = dashboard::parse_loopback_port(&saved) {
                let existing = format!("http://127.0.0.1:{p}/");
                if dashboard::probe_running(&existing) {
                    println!("PagerDuty dashboard: {existing}  (already running)");
                    let _ = std::io::Write::flush(&mut std::io::stdout());
                    if !args.has("--no-open") {
                        util::open_browser(&existing);
                    }
                    return 0;
                }
            }
        }
    }
    let listener = match dashboard::bind(port) {
        Ok(l) => l,
        Err(e) => return fail(false, &format!("cannot listen on 127.0.0.1:{port}: {e}")),
    };
    let actual = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    let url = format!("http://127.0.0.1:{actual}/");
    let _ = ctx.paths.ensure();
    let _ = util::write_private(
        &ctx.paths.dashboard_url_file(),
        format!("{url}\n").as_bytes(),
    );
    println!("PagerDuty dashboard: {url}  (Ctrl-C to stop)");
    let _ = std::io::Write::flush(&mut std::io::stdout());
    if !args.has("--no-open") {
        util::open_browser(&url);
    }
    dashboard::serve(ctx, listener);
    0
}

fn cmd_install(ctx: &Ctx, args: &Args, install_it: bool) -> i32 {
    let json_out = args.has("--json");
    let agents = match install::parse_agents(args.get("--agents").unwrap_or("")) {
        Ok(a) => a,
        Err(e) => return fail(json_out, &e),
    };
    let exe = match std::env::current_exe().and_then(|p| p.canonicalize()) {
        Ok(p) => p,
        Err(e) => return fail(json_out, &format!("cannot find pdctl's own path: {e}")),
    };
    if let Err(e) = ctx.paths.ensure() {
        return fail(json_out, &e.to_string());
    }
    let installer = install::Installer::from_env(ctx.paths.home.clone(), exe);
    let results = if install_it {
        installer.install(&agents)
    } else {
        installer.uninstall(&agents)
    };
    let failed = results
        .iter()
        .any(|r| r.outcome == install::Outcome::Failed);
    if json_out {
        print_json(
            &json!({"ok": !failed, "results": results.iter().map(|r| r.to_json()).collect::<Vec<_>>()}),
        );
    } else {
        for r in &results {
            println!(
                "{:<15} {:<9} {}",
                r.agent.title(),
                r.outcome.as_str(),
                r.detail
            );
        }
    }
    if failed {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn action_accepts_positional_and_flag_ids_and_durations() {
        let a = parse_args(&argv("snooze P1 --duration 1h --json")).unwrap();
        let p = action_params(&a).unwrap();
        assert_eq!(
            (p.action.as_str(), p.incident_id.as_str(), p.minutes),
            ("snooze", "P1", Some(60))
        );
        let a = parse_args(&argv("snooze --id P2 --minutes 15")).unwrap();
        let p = action_params(&a).unwrap();
        assert_eq!((p.incident_id.as_str(), p.minutes), ("P2", Some(15)));
        let a = parse_args(&argv("resolve P3 --confirm --json")).unwrap();
        assert_eq!(action_params(&a).unwrap().action, "resolve");
        let a = parse_args(&[
            "note".into(),
            "P4".into(),
            "--note".into(),
            "Scaled up the pool".into(),
        ])
        .unwrap();
        assert_eq!(
            action_params(&a).unwrap().note.as_deref(),
            Some("Scaled up the pool")
        );
        let a = parse_args(&argv("acknowledge P5")).unwrap();
        assert_eq!(action_params(&a).unwrap().action, "ack");
        assert!(action_params(&parse_args(&argv("explode P1")).unwrap()).is_err());
    }

    #[test]
    fn tokens_are_refused_in_argv() {
        assert!(parse_args(&argv("--token=abc")).is_err());
        // `--token` is a flag; a value after it is a positional that setup refuses.
        let a = parse_args(&argv("--token u+secret")).unwrap();
        assert!(a.has("--token"));
        assert_eq!(a.pos, vec!["u+secret"]);
    }

    #[test]
    fn unknown_options_are_usage_errors() {
        assert!(parse_args(&argv("--frobnicate")).is_err());
        assert!(parse_args(&argv("--id")).is_err());
        assert_eq!(run(&argv("--version")), 0);
        assert_eq!(run(&argv("nonsense")), 2);
    }

    #[test]
    fn help_mentions_every_command() {
        let h = help_text();
        for c in [
            "mcp",
            "setup",
            "login",
            "doctor",
            "status",
            "snapshot",
            "call",
            "action",
            "runbooks",
            "dashboard",
            "install",
            "uninstall",
            "--version",
            "audit",
        ] {
            assert!(h.contains(c), "{c}");
        }
    }
}
