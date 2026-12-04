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

//! A stand-in for `claude`, `codex`, `gemini`, `opencode` and `launchctl`, for the
//! tests of `vrelay agents`. The tests link this one binary under each name
//! into a scratch folder and run it by that name; it acts as the name it was
//! run by. Its state lives in `.state/` beside the link, so nothing outside
//! the scratch folder is read or written except `$HOME`, which the test sets
//! to its own scratch home.
//!
//! Every run adds a line to `.state/calls.log`: the name, the arguments, and
//! the `HOME` and `XDG_CONFIG_HOME` it saw. A line in `.state/fail` (a piece
//! of text) makes any run whose arguments contain it fail.
//!
//! `launchctl` only records that it was called, and fails: no test of the
//! agents may ever reach launchd.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

fn state_dir(exe: &Path) -> PathBuf {
    exe.parent().unwrap().join(".state")
}

fn read_json(p: &Path) -> Vec<Value> {
    fs::read_to_string(p)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn write_json(p: &Path, v: &[Value]) {
    fs::write(p, serde_json::to_string_pretty(v).unwrap()).unwrap();
}

fn die(msg: &str) -> ! {
    eprintln!("{msg}");
    std::process::exit(1);
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let dst = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_tree(&e.path(), &dst);
        } else {
            fs::copy(e.path(), dst).unwrap();
        }
    }
}

fn claude(args: &[String], state: &Path) {
    let markets_path = state.join("markets.json");
    let plugins_path = state.join("plugins.json");
    let mut markets = read_json(&markets_path);
    let mut plugins = read_json(&plugins_path);
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["plugin", "marketplace", "list", "--json"] => {
            println!("{}", serde_json::to_string(&markets).unwrap());
        }
        ["plugin", "marketplace", "add", dir] => {
            let text = fs::read_to_string(Path::new(dir).join(".claude-plugin/marketplace.json"))
                .unwrap_or_else(|e| die(&format!("no marketplace in {dir}: {e}")));
            let name = serde_json::from_str::<Value>(&text).unwrap()["name"]
                .as_str()
                .unwrap()
                .to_string();
            if markets.iter().any(|m| m["name"] == name) {
                die(&format!("marketplace {name} already exists"));
            }
            markets.push(json!({"name": name, "path": dir}));
            write_json(&markets_path, &markets);
        }
        ["plugin", "marketplace", "remove", name] => {
            if !markets.iter().any(|m| m["name"] == *name) {
                die(&format!("marketplace {name} not found"));
            }
            markets.retain(|m| m["name"] != *name);
            plugins.retain(|p| !p["id"].as_str().unwrap().ends_with(&format!("@{name}")));
            write_json(&markets_path, &markets);
            write_json(&plugins_path, &plugins);
        }
        ["plugin", "marketplace", "update", name] => {
            if !markets.iter().any(|m| m["name"] == *name) {
                die(&format!("marketplace {name} not found"));
            }
        }
        ["plugin", "list", "--json"] => {
            println!("{}", serde_json::to_string(&plugins).unwrap());
        }
        ["plugin", "install", id, "--scope", scope] => {
            let market = id.split('@').nth(1).unwrap_or("");
            if !markets.iter().any(|m| m["name"] == market) {
                die(&format!("plugin {id} not found in any marketplace"));
            }
            if !plugins.iter().any(|p| p["id"] == *id) {
                plugins.push(json!({"id": id, "scope": scope}));
                write_json(&plugins_path, &plugins);
            }
        }
        ["plugin", "update", id, "--scope", _] => {
            if !plugins.iter().any(|p| p["id"] == *id) {
                die(&format!("plugin {id} is not installed"));
            }
        }
        ["plugin", "uninstall", id, "--scope", _] => {
            if !plugins.iter().any(|p| p["id"] == *id) {
                die(&format!("plugin {id} is not installed"));
            }
            plugins.retain(|p| p["id"] != *id);
            write_json(&plugins_path, &plugins);
        }
        other => die(&format!("claude stub: unsupported arguments {other:?}")),
    }
}

/// `codex plugin ...`, as codex-cli 0.173.0 behaves (checked in a scratch
/// CODEX_HOME): a marketplace is a folder with `.agents/plugins/
/// marketplace.json`, its plugins have a `.codex-plugin/plugin.json` and an
/// `.mcp.json`, `plugin add` and `plugin remove` can be repeated, and a second
/// marketplace of the same name from another folder is refused.
fn codex(args: &[String], state: &Path) {
    let markets_path = state.join("cmarkets.json");
    let plugins_path = state.join("cplugins.json");
    let mut markets = read_json(&markets_path);
    let mut plugins = read_json(&plugins_path);
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["plugin", "marketplace", "list"] => {
            if markets.is_empty() {
                println!("No plugin marketplaces in scope.");
            } else {
                println!("MARKETPLACE  ROOT");
                for m in &markets {
                    println!(
                        "{}  {}",
                        m["name"].as_str().unwrap(),
                        m["path"].as_str().unwrap()
                    );
                }
            }
        }
        ["plugin", "marketplace", "add", dir] => {
            let text = fs::read_to_string(Path::new(dir).join(".agents/plugins/marketplace.json"))
                .unwrap_or_else(|e| {
                    die(&format!("marketplace manifest was not found in {dir}: {e}"))
                });
            let name = serde_json::from_str::<Value>(&text).unwrap()["name"]
                .as_str()
                .unwrap()
                .to_string();
            if let Some(m) = markets.iter().find(|m| m["name"] == name) {
                if m["path"] == *dir {
                    println!("Marketplace `{name}` is already added from {dir}.");
                    return;
                }
                die(&format!(
                    "marketplace '{name}' is already added from a different source; remove it before adding this source"
                ));
            }
            markets.push(json!({"name": name, "path": dir}));
            write_json(&markets_path, &markets);
            println!("Added marketplace `{name}` from {dir}.");
        }
        ["plugin", "marketplace", "remove", name] => {
            if !markets.iter().any(|m| m["name"] == *name) {
                die(&format!(
                    "marketplace `{name}` is not configured or installed"
                ));
            }
            markets.retain(|m| m["name"] != *name);
            write_json(&markets_path, &markets);
            println!("Removed marketplace `{name}`.");
        }
        ["plugin", "add", id] => {
            let (plugin, market) = id
                .split_once('@')
                .unwrap_or_else(|| die("need PLUGIN@MARKETPLACE"));
            let root = markets
                .iter()
                .find(|m| m["name"] == market)
                .map(|m| PathBuf::from(m["path"].as_str().unwrap()))
                .unwrap_or_else(|| die(&format!("marketplace `{market}` is not available")));
            let manifest: Value = serde_json::from_str(
                &fs::read_to_string(root.join(".agents/plugins/marketplace.json")).unwrap(),
            )
            .unwrap();
            let entry = manifest["plugins"]
                .as_array()
                .and_then(|l| l.iter().find(|p| p["name"] == plugin))
                .unwrap_or_else(|| {
                    die(&format!(
                        "plugin `{plugin}` was not found in marketplace `{market}`"
                    ))
                });
            if entry["source"]["source"] != "local" {
                die("stub: only local plugin sources");
            }
            let rel = entry["source"]["path"].as_str().unwrap();
            if !rel.starts_with("./") {
                die("local plugin paths start with ./");
            }
            let dir = root.join(rel.trim_start_matches("./"));
            let pm: Value = serde_json::from_str(
                &fs::read_to_string(dir.join(".codex-plugin/plugin.json"))
                    .unwrap_or_else(|e| die(&format!("missing plugin manifest: {e}"))),
            )
            .unwrap_or_else(|e| die(&format!("bad plugin manifest: {e}")));
            if pm["name"] != plugin {
                die("the plugin manifest names another plugin");
            }
            serde_json::from_str::<Value>(
                &fs::read_to_string(dir.join(".mcp.json"))
                    .unwrap_or_else(|e| die(&format!("no .mcp.json: {e}"))),
            )
            .unwrap_or_else(|e| die(&format!("bad .mcp.json: {e}")));
            plugins.retain(|p| p["pluginId"] != *id);
            plugins.push(json!({
                "pluginId": id, "name": plugin, "marketplaceName": market,
                "version": pm["version"], "installed": true, "enabled": true,
                "mcp": fs::read_to_string(dir.join(".mcp.json")).unwrap(),
            }));
            write_json(&plugins_path, &plugins);
            println!("Added plugin `{plugin}` from marketplace `{market}`.");
        }
        ["plugin", "list", "--json"] => {
            println!("{}", json!({"installed": plugins, "available": []}));
        }
        ["plugin", "remove", id] => {
            plugins.retain(|p| p["pluginId"] != *id);
            write_json(&plugins_path, &plugins);
            println!("Removed plugin `{id}`.");
        }
        other => die(&format!("codex stub: unsupported arguments {other:?}")),
    }
}

/// `opencode mcp add --global NAME -- COMMAND ARGS...`: adds the entry to the
/// global config as text, so comments already in the file stay.
fn opencode(args: &[String]) {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let ["mcp", "add", "--global", name, "--", command @ ..] = a.as_slice() else {
        die(&format!("opencode stub: unsupported arguments {a:?}"));
    };
    let base = match std::env::var("XDG_CONFIG_HOME") {
        Ok(x) if !x.is_empty() => PathBuf::from(x),
        _ => PathBuf::from(std::env::var("HOME").unwrap()).join(".config"),
    };
    let dir = base.join("opencode");
    fs::create_dir_all(&dir).unwrap();
    let file = ["opencode.jsonc", "opencode.json"]
        .iter()
        .map(|n| dir.join(n))
        .find(|p| p.exists())
        .unwrap_or_else(|| dir.join("opencode.jsonc"));
    let entry = format!(
        "\"{name}\": {{\"type\": \"local\", \"command\": {}}}",
        serde_json::to_string(command).unwrap()
    );
    let text = fs::read_to_string(&file).unwrap_or_else(|_| "{\n}\n".to_string());
    if text.contains(&format!("\"{name}\"")) {
        return; // already there
    }
    let new = if let Some(i) = text.find("\"mcp\": {") {
        let at = i + "\"mcp\": {".len();
        format!("{}\n    {entry},{}", &text[..at], &text[at..])
    } else {
        let at = text.find('{').unwrap() + 1;
        format!(
            "{}\n  \"mcp\": {{\n    {entry}\n  }},{}",
            &text[..at],
            &text[at..]
        )
    };
    fs::write(&file, new).unwrap();
}

/// `gemini extensions install|uninstall|list`, with its extensions in
/// `$HOME/.gemini/extensions`.
fn gemini(args: &[String]) {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let root = PathBuf::from(std::env::var("HOME").unwrap()).join(".gemini/extensions");
    match a.as_slice() {
        ["extensions", "install", source, flags @ ..] => {
            if !flags.contains(&"--consent") {
                die("gemini stub: install without --consent would prompt");
            }
            let manifest = fs::read_to_string(Path::new(source).join("gemini-extension.json"))
                .unwrap_or_else(|e| die(&format!("no gemini-extension.json in {source}: {e}")));
            let name = serde_json::from_str::<Value>(&manifest).unwrap()["name"]
                .as_str()
                .unwrap()
                .to_string();
            let dst = root.join(&name);
            if dst.exists() {
                die(&format!(
                    "Extension \"{name}\" is already installed. Please uninstall it first."
                ));
            }
            copy_tree(Path::new(source), &dst);
            fs::write(
                dst.join(".gemini-extension-install.json"),
                serde_json::to_string_pretty(&json!({"source": source, "type": "local"})).unwrap(),
            )
            .unwrap();
        }
        ["extensions", "uninstall", name] => {
            let dst = root.join(name);
            if !dst.exists() {
                die(&format!("Extension \"{name}\" not found."));
            }
            fs::remove_dir_all(dst).unwrap();
        }
        ["extensions", "list"] => {
            for e in fs::read_dir(&root).into_iter().flatten().flatten() {
                println!("{}", e.file_name().to_string_lossy());
            }
        }
        other => die(&format!("gemini stub: unsupported arguments {other:?}")),
    }
}

fn main() {
    let argv0 = PathBuf::from(std::env::args_os().next().unwrap());
    let name = argv0.file_name().unwrap().to_string_lossy().to_string();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let state = state_dir(&argv0);
    fs::create_dir_all(&state).unwrap();
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| "-".into());
    let mut log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(state.join("calls.log"))
        .unwrap();
    writeln!(
        log,
        "{name} {} | HOME={} XDG={}",
        args.join(" "),
        var("HOME"),
        var("XDG_CONFIG_HOME")
    )
    .unwrap();
    let joined = args.join(" ");
    for pattern in fs::read_to_string(state.join("fail"))
        .unwrap_or_default()
        .lines()
    {
        if !pattern.is_empty() && joined.contains(pattern) {
            die(&format!("{name} stub: forced failure on {pattern:?}"));
        }
    }
    match name.as_str() {
        "claude" => claude(&args, &state),
        "codex" => codex(&args, &state),
        "opencode" => opencode(&args),
        "gemini" => gemini(&args),
        "launchctl" => {
            fs::write(state.join("launchctl-called"), &joined).unwrap();
            die("launchctl stub: a test of the agents must never reach launchd");
        }
        other => die(&format!(
            "fake_agent run as {other:?}: link it as claude, codex, gemini, opencode or launchctl"
        )),
    }
}
