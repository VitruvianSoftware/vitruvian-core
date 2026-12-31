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

//! `vrelay agents`: each agent's install and uninstall, run in a scratch home
//! against stand-ins for `claude`, `gemini` and `opencode` (testdata/
//! fake_agent.rs). Nothing real is reachable: the programs the installer may
//! run are found only in the scratch folder, they run with `HOME` set to the
//! scratch home, and a stand-in `launchctl` that fails if anything calls it
//! sits beside them.

use std::collections::BTreeMap;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::agents::*;
use crate::state::test_dir;

// ------------------------------------------------------------------ setup

type LookPath = dyn Fn(&str) -> Option<PathBuf>;
type Setup = fn(&Rig);

pub(crate) fn runfile(rel: &str) -> PathBuf {
    let base = std::env::var("TEST_SRCDIR").expect("run under bazel test");
    PathBuf::from(base)
        .join("_main/apps/suites/vitruvian-relay/connector")
        .join(rel)
}

fn executable(p: &Path, body: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, body).unwrap();
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A scratch machine: a home, a folder of programs (the only place the
/// installer looks), vrelay's state folder, and a vrelay to point agents at.
struct Rig {
    root: PathBuf,
    home: PathBuf,
    bin: PathBuf,
    data: PathBuf,
    cmd: PathBuf,
    config_home: Option<PathBuf>,
    plugin: Plugin,
    run: ExecRunner,
    look: Box<LookPath>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// `present` is which of `claude`, `codex`, `gemini`, `opencode` and `agy` exist.
fn rig(name: &str, present: &[&str]) -> Rig {
    rig_with(name, present, None)
}

fn rig_with(name: &str, present: &[&str], xdg: Option<&str>) -> Rig {
    let root = test_dir(name);
    let home = root.join("home");
    let bin = root.join("bin");
    let data = root.join("vrelay-state");
    for d in [&home, &bin] {
        std::fs::create_dir_all(d).unwrap();
    }
    let fake = runfile("fake_agent");
    assert!(fake.exists(), "no {}", fake.display());
    for n in present {
        if *n == "agy" {
            executable(&bin.join("agy"), "#!/bin/sh\nexit 0\n");
        } else {
            symlink(&fake, bin.join(n)).unwrap();
        }
    }
    // Never called, by any test: it fails and leaves a mark if it is.
    symlink(&fake, bin.join("launchctl")).unwrap();
    let cmd = root.join("installed/vrelay");
    executable(&cmd, "#!/bin/sh\nexit 0\n");
    let config_home = xdg.map(|x| root.join(x));
    let search = bin.clone();
    Rig {
        run: ExecRunner {
            home: home.clone(),
            config_home: config_home.clone(),
        },
        look: Box::new(move |n| {
            let p = search.join(n);
            p.is_file().then_some(p)
        }),
        plugin: Plugin::embedded(),
        root,
        home,
        bin,
        data,
        cmd,
        config_home,
    }
}

impl Rig {
    fn inst(&self) -> Installer<'_> {
        Installer {
            home: self.home.clone(),
            config_home: self.config_home.clone(),
            data_dir: self.data.clone(),
            command: self.cmd.clone(),
            plugin: &self.plugin,
            run: &self.run,
            look_path: &*self.look,
        }
    }

    fn install(&self, a: Agent) -> Report {
        self.inst().install(&[a]).remove(0)
    }

    fn uninstall(&self, a: Agent) -> Report {
        self.inst().uninstall(&[a]).remove(0)
    }

    fn state(&self) -> PathBuf {
        self.bin.join(".state")
    }

    /// Every run of a stand-in, as `name args`, oldest first.
    fn calls(&self) -> Vec<String> {
        self.raw_calls()
            .iter()
            .map(|l| l.split(" | ").next().unwrap().to_string())
            .collect()
    }

    fn raw_calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.state().join("calls.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn calls_to(&self, program: &str) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter(|c| c.starts_with(&format!("{program} ")))
            .collect()
    }

    /// Makes every run whose arguments contain `pattern` fail.
    fn fail_on(&self, pattern: &str) {
        std::fs::create_dir_all(self.state()).unwrap();
        std::fs::write(self.state().join("fail"), pattern).unwrap();
    }

    fn stop_failing(&self) {
        let _ = std::fs::remove_file(self.state().join("fail"));
    }

    fn json_state(&self, name: &str) -> Vec<Value> {
        std::fs::read_to_string(self.state().join(name))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn set_markets(&self, markets: Value) {
        std::fs::create_dir_all(self.state()).unwrap();
        std::fs::write(self.state().join("markets.json"), markets.to_string()).unwrap();
    }

    /// A checkout-like folder holding a marketplace of the same name.
    fn checkout_marketplace(&self) -> PathBuf {
        let dir = self.root.join("checkout");
        std::fs::create_dir_all(dir.join(".claude-plugin")).unwrap();
        std::fs::write(
            dir.join(".claude-plugin/marketplace.json"),
            json!({"name": NAME, "plugins": []}).to_string(),
        )
        .unwrap();
        dir
    }

    fn claude_dir(&self) -> PathBuf {
        self.data.join("agents/claude-code")
    }

    fn antigravity_dir(&self) -> PathBuf {
        self.home.join(".gemini/config/plugins").join(NAME)
    }

    fn codex_dir(&self) -> PathBuf {
        self.data.join("agents/codex")
    }

    fn desktop_dir(&self) -> PathBuf {
        self.home.join("Library/Application Support/Claude")
    }

    fn desktop_config(&self) -> PathBuf {
        self.desktop_dir().join("claude_desktop_config.json")
    }

    fn gemini_source(&self) -> PathBuf {
        self.data.join("agents/gemini")
    }

    fn opencode_dir(&self) -> PathBuf {
        match &self.config_home {
            Some(c) => c.join("opencode"),
            None => self.home.join(".config/opencode"),
        }
    }
}

fn read_json(p: &Path) -> Value {
    serde_json::from_str(
        &std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// Every file under `dir` (relative path -> bytes).
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                out.insert(
                    p.strip_prefix(base).unwrap().display().to_string(),
                    std::fs::read(&p).unwrap(),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn embedded(path: &str) -> &'static str {
    EMBEDDED.iter().find(|(p, _)| *p == path).unwrap().1
}

fn assert_server(v: &Value, cmd: &Path) {
    let s = &v["mcpServers"][NAME];
    assert_eq!(s["command"], cmd.to_str().unwrap());
    assert_eq!(s["args"], json!(["mcp"]));
    assert_eq!(v["mcpServers"].as_object().unwrap().len(), 1);
}

/// What `agents install` writes for Antigravity: the same server, under the
/// short key (see `ANTIGRAVITY_SERVER`), and nothing under the long one.
fn assert_agy_server(v: &Value, cmd: &Path) {
    let s = &v["mcpServers"]["vrelay"];
    assert_eq!(s["command"], cmd.to_str().unwrap());
    assert_eq!(s["args"], json!(["mcp"]));
    assert_eq!(
        v["mcpServers"].as_object().unwrap().len(),
        1,
        "only the short key, never both: {v}"
    );
    assert!(v["mcpServers"].get(NAME).is_none(), "{v}");
}

// ---------------------------------------------------------- the plugin

#[test]
fn the_embedded_plugin_is_every_file_of_the_plugin_folder() {
    let root = runfile("plugin");
    let mut on_disk = tree(&root);
    // The Claude Desktop extension is zipped by `package`, not built in.
    let desktop: Vec<String> = on_disk
        .keys()
        .filter(|k| k.starts_with(NOT_EMBEDDED))
        .cloned()
        .collect();
    assert_eq!(
        desktop,
        [
            "claude-desktop/manifest.json",
            "claude-desktop/server/launch.sh"
        ]
    );
    on_disk.retain(|k, _| !k.starts_with(NOT_EMBEDDED));
    let built_in: BTreeMap<String, Vec<u8>> = EMBEDDED
        .iter()
        .map(|(p, c)| (p.to_string(), c.as_bytes().to_vec()))
        .collect();
    assert_eq!(
        on_disk.keys().collect::<Vec<_>>(),
        built_in.keys().collect::<Vec<_>>(),
        "a file of connector/plugin/ is not in agents.rs EMBEDDED (or the reverse); claude-desktop/ is the one folder that is not built in"
    );
    for (p, bytes) in &on_disk {
        assert_eq!(bytes, &built_in[p], "{p} differs from what is built in");
    }
}

#[test]
fn the_manifests_parse_and_agree_on_name_version_and_description() {
    let files = [
        ".claude-plugin/plugin.json",
        ".codex-plugin/plugin.json",
        "plugin.json",
    ];
    let parsed: Vec<Value> = files
        .iter()
        .map(|f| serde_json::from_str(embedded(f)).unwrap_or_else(|e| panic!("{f}: {e}")))
        .collect();
    for (f, v) in files.iter().zip(&parsed) {
        assert_eq!(v["name"], NAME, "{f}");
        assert_eq!(v["version"], crate::version::VERSION, "{f}");
        assert!(
            v["description"].as_str().is_some_and(|d| d.len() > 40),
            "{f}"
        );
        assert_eq!(v["description"], parsed[0]["description"], "{f}");
    }
    // The Codex manifest points at the skills and the server file by the
    // names every plugin folder here uses.
    let codex = read_json_str(embedded(".codex-plugin/plugin.json"));
    assert_eq!(codex["skills"], "./skills/");
    assert_eq!(codex["mcpServers"], "./.mcp.json");
    assert_eq!(
        codex["interface"]["displayName"],
        "Vitruvian Desktop Relay MCP"
    );
    // Claude Code and Antigravity read the same manifest.
    assert_eq!(
        embedded(".claude-plugin/plugin.json"),
        embedded("plugin.json")
    );
    for f in [".mcp.json", "mcp_config.json"] {
        serde_json::from_str::<Value>(embedded(f)).unwrap();
    }
    assert_eq!(NAME, crate::mcp::SERVER_NAME);
}

#[test]
fn every_manifest_starts_the_same_server_running_vrelay_mcp() {
    // Claude Code's file names the server for the plugin; Antigravity's has
    // the short key (its tool names are mcp_<plugin>_<server>_<tool>, capped
    // at 64 characters), but starts the very same command.
    let entry = |f: &str, key: &str| read_json_str(embedded(f))["mcpServers"][key].clone();
    let want = entry(".mcp.json", NAME);
    assert_eq!(entry("mcp_config.json", "vrelay"), want, "mcp_config.json");
    for f in [".mcp.json", "mcp_config.json"] {
        assert_eq!(
            read_json_str(embedded(f))["mcpServers"]
                .as_object()
                .unwrap()
                .len(),
            1,
            "{f}"
        );
    }
    assert!(
        read_json_str(embedded("mcp_config.json"))["mcpServers"]
            .get(NAME)
            .is_none(),
        "the long server key is back in mcp_config.json"
    );
    assert_eq!(want["command"], "sh");
    assert_eq!(want["args"][0], "-c");
    let script = want["args"][1].as_str().unwrap();
    // The installed binary's own path, then a vrelay on PATH, then an install link.
    assert!(
        script.contains("$HOME/.local/share/vrelay/vrelay"),
        "{script}"
    );
    assert!(script.contains("command -v vrelay"), "{script}");
    assert!(script.contains("exit 127"), "{script}");
    assert!(script.contains("connector#install-and-remove"), "{script}");
    assert!(script.ends_with("exec \"$v\" mcp"), "{script}");
}

fn read_json_str(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

/// Runs the shipped command as an agent would, with a scratch HOME and PATH.
fn run_shipped(home: &Path, path: &str) -> (i32, String, String) {
    let script = read_json_str(embedded(".mcp.json"))["mcpServers"][NAME]["args"][1]
        .as_str()
        .unwrap()
        .to_string();
    let out = std::process::Command::new("/bin/sh")
        .args(["-c", &script])
        .env_clear()
        .env("HOME", home)
        .env("PATH", path)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into(),
        String::from_utf8_lossy(&out.stderr).into(),
    )
}

#[test]
fn the_shipped_command_fails_with_an_install_link_when_vrelay_is_missing() {
    let r = rig("shipped-missing", &[]);
    let (code, out, err) = run_shipped(&r.home, r.bin.to_str().unwrap());
    assert_eq!(code, 127, "{out}{err}");
    assert!(out.is_empty(), "stdout is the protocol's: {out}");
    assert!(
        err.contains("the vrelay connector is not installed"),
        "{err}"
    );
    assert!(err.contains("https://github.com/VitruvianSoftware/vitruvian-core/tree/main/apps/suites/vitruvian-relay/connector#install-and-remove"), "{err}");
}

#[test]
fn the_shipped_command_runs_the_installed_vrelay_by_its_full_path_then_one_on_path() {
    let r = rig("shipped-runs", &[]);
    // The installed one wins over PATH.
    let installed = r.home.join(".local/share/vrelay/vrelay");
    executable(&installed, "#!/bin/sh\necho installed \"$@\"\n");
    executable(&r.bin.join("vrelay"), "#!/bin/sh\necho on-path \"$@\"\n");
    let (code, out, err) = run_shipped(&r.home, r.bin.to_str().unwrap());
    assert_eq!((code, out.as_str()), (0, "installed mcp\n"), "{err}");
    // With none installed, the one on PATH.
    std::fs::remove_file(&installed).unwrap();
    let (code, out, _) = run_shipped(&r.home, r.bin.to_str().unwrap());
    assert_eq!((code, out.as_str()), (0, "on-path mcp\n"));
}

#[test]
fn the_skills_are_there_and_say_what_they_should() {
    let setup = embedded("skills/vrelay-setup/SKILL.md");
    let control = embedded("skills/vrelay-control/SKILL.md");
    let plugin = Plugin::embedded();
    assert_eq!(
        plugin.skill_names().unwrap(),
        ["vrelay-control", "vrelay-setup"]
    );
    for (name, text) in [("vrelay-setup", setup), ("vrelay-control", control)] {
        let front = text
            .strip_prefix("---\n")
            .unwrap()
            .split("\n---\n")
            .next()
            .unwrap();
        assert!(front.contains(&format!("name: {name}\n")), "{name}");
        let desc = front
            .lines()
            .find_map(|l| l.strip_prefix("description: "))
            .unwrap();
        assert!(
            desc.len() > 60 && desc.len() <= 1024,
            "{name}: {}",
            desc.len()
        );
    }
    for t in crate::mcp::TOOL_NAMES {
        assert!(
            control.contains(&format!("`{t}`")),
            "vrelay-control does not mention {t}"
        );
    }
    for needed in [
        "vrelay login",
        "install --from",
        "rules.toml",
        "reload_rules",
        "Client ID",
        "client ID",
    ] {
        assert!(
            setup.contains(needed) || needed == "Client ID" || needed == "client ID",
            "vrelay-setup lacks {needed}"
        );
    }
    assert!(setup.contains("Client ID") || setup.contains("client ID"));
    // The agent is told to leave sign-in and rules to the person.
    assert!(setup.contains("Never ask for a password"));
    assert!(control.contains("Do not edit `rules.toml`"));
    // Resuming is the person's, in a terminal: the skill says so and says why.
    assert!(control.contains("`vrelay resume` in a terminal"));
    assert!(control.contains("kill switch"));
    assert!(
        !control.contains("`resume`"),
        "the control skill names a resume tool"
    );
}

#[test]
fn the_plugin_version_is_a_release_please_extra_file() {
    let config = read_json(&runfile("release-please-config.json"));
    let pkg = &config["packages"]["apps/suites/vitruvian-relay/connector"];
    let extra: Vec<(String, String, String)> = pkg["extra-files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["type"].as_str().unwrap().to_string(),
                e["path"].as_str().unwrap().to_string(),
                e["jsonpath"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect();
    // Every manifest that carries a version must be bumped with the connector,
    // the Claude Desktop extension's too.
    let mut versioned = Vec::new();
    for (p, text) in tree(&runfile("plugin")) {
        if p.ends_with(".json")
            && serde_json::from_slice::<Value>(&text).is_ok_and(|v| v.get("version").is_some())
        {
            versioned.push(format!("plugin/{p}"));
        }
    }
    versioned.sort();
    assert_eq!(
        versioned,
        [
            "plugin/.claude-plugin/plugin.json",
            "plugin/.codex-plugin/plugin.json",
            "plugin/claude-desktop/manifest.json",
            "plugin/plugin.json",
        ]
    );
    for path in versioned {
        assert!(
            extra.contains(&("json".to_string(), path.clone(), "$.version".to_string())),
            "{path} is not a release-please extra file: {extra:?}"
        );
    }
}

// ------------------------------------------------------------ parsing

#[test]
fn agent_lists_are_parsed() {
    assert_eq!(parse_agents("").unwrap(), ALL.to_vec());
    assert_eq!(parse_agents("all").unwrap(), ALL.to_vec());
    assert_eq!(
        parse_agents(" Claude-Code , codex,codex ").unwrap(),
        [Agent::ClaudeCode, Agent::Codex]
    );
    assert_eq!(parse_agents("opencode").unwrap(), [Agent::OpenCode]);
    assert!(parse_agents("claude")
        .unwrap_err()
        .contains("unknown agent"));
    assert!(parse_agents(",").unwrap_err().contains("no agents"));
    assert_eq!(
        ALL.iter().map(|a| a.id()).collect::<Vec<_>>(),
        [
            "claude-code",
            "antigravity",
            "opencode",
            "codex",
            "claude-desktop"
        ]
    );
    assert_eq!(
        ALL.iter().map(|a| a.title()).collect::<Vec<_>>(),
        [
            "Claude Code",
            "Antigravity",
            "OpenCode",
            "Codex",
            "Claude Desktop"
        ]
    );
    assert_eq!(
        parse_agents("codex, claude-desktop").unwrap(),
        [Agent::Codex, Agent::ClaudeDesktop]
    );
}

#[test]
fn relative_folders_are_refused_before_anything_runs() {
    let r = rig("relative", &["claude", "opencode", "codex"]);
    for bad in 0..3 {
        let mut i = r.inst();
        match bad {
            0 => i.data_dir = PathBuf::from("relative/state"),
            1 => i.home = PathBuf::from("relative/home"),
            _ => i.config_home = Some(PathBuf::from("relative/config")),
        }
        for reports in [i.install(&ALL), i.uninstall(&ALL)] {
            assert_eq!(reports.len(), ALL.len());
            for rep in reports {
                assert_eq!(rep.outcome, Outcome::Failed, "{bad}: {rep:?}");
                assert!(rep.detail.contains("must be an absolute path"), "{rep:?}");
            }
        }
    }
    assert!(r.calls().is_empty());
    assert!(!r.data.exists());
    // And a relative vrelay path.
    let mut i = r.inst();
    i.command = PathBuf::from("vrelay");
    let reps = i.install(&ALL);
    assert!(
        reps.iter()
            .all(|x| x.outcome == Outcome::Failed || x.outcome == Outcome::Skipped),
        "{reps:?}"
    );
    assert!(
        reps.iter()
            .any(|x| x.detail.contains("vrelay path must be absolute")),
        "{reps:?}"
    );
    assert!(r.calls().is_empty(), "{:?}", r.calls());
}

// -------------------------------------------------------- Claude Code

#[test]
fn claude_install_registers_a_one_plugin_marketplace_that_runs_this_vrelay() {
    let r = rig("claude-install", &["claude"]);
    let rep = r.install(Agent::ClaudeCode);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(
        rep.detail
            .contains("vitruvian-desktop-relay-mcp@vitruvian-desktop-relay-mcp"),
        "{rep:?}"
    );
    let dir = r.claude_dir();
    let market = read_json(&dir.join(".claude-plugin/marketplace.json"));
    assert_eq!(market["name"], NAME);
    assert_eq!(market["owner"]["name"], "VitruvianSoftware");
    let entry = &market["plugins"][0];
    assert_eq!(entry["name"], NAME);
    assert_eq!(entry["source"], "./plugin");
    assert_eq!(entry["version"], crate::version::VERSION);
    assert_eq!(market["plugins"].as_array().unwrap().len(), 1);
    // The agent runs this vrelay by its full path, not the shipped `sh -c`.
    assert_server(&read_json(&dir.join("plugin/.mcp.json")), &r.cmd);
    assert_eq!(
        std::fs::read_to_string(dir.join("plugin/.claude-plugin/plugin.json")).unwrap(),
        embedded(".claude-plugin/plugin.json")
    );
    for s in ["vrelay-setup", "vrelay-control"] {
        assert_eq!(
            std::fs::read_to_string(dir.join(format!("plugin/skills/{s}/SKILL.md"))).unwrap(),
            embedded(&format!("skills/{s}/SKILL.md"))
        );
    }
    // Registered through claude's own commands, as the person whose home it is.
    assert_eq!(
        r.calls(),
        [
            // First, that no marketplace of this name is someone else's, then
            // what an earlier version may have left (nothing here).
            "claude plugin marketplace list --json".to_string(),
            "claude plugin marketplace list --json".to_string(),
            format!("claude plugin marketplace add {}", dir.display()),
            "claude plugin list --json".to_string(),
            "claude plugin install vitruvian-desktop-relay-mcp@vitruvian-desktop-relay-mcp --scope user".to_string(),
        ]
    );
    let home = format!("HOME={}", r.home.display());
    assert!(
        r.raw_calls()
            .iter()
            .all(|l| l.contains(&home) && l.ends_with("XDG=-")),
        "{:?}",
        r.raw_calls()
    );
    assert_eq!(r.json_state("plugins.json").len(), 1);
}

#[test]
fn claude_install_twice_changes_nothing_and_refreshes_the_installed_copy() {
    let r = rig("claude-twice", &["claude"]);
    assert_eq!(r.install(Agent::ClaudeCode).outcome, Outcome::Installed);
    let files = tree(&r.data);
    let again = r.install(Agent::ClaudeCode);
    assert_eq!(again.outcome, Outcome::Installed, "{again:?}");
    assert_eq!(tree(&r.data), files);
    assert_eq!(r.json_state("markets.json").len(), 1);
    assert_eq!(r.json_state("plugins.json").len(), 1);
    let calls = r.calls();
    // Marketplace added once, plugin installed once; the second run asks
    // claude to take the new files instead.
    assert_eq!(
        calls
            .iter()
            .filter(|c| c.contains("marketplace add"))
            .count(),
        1,
        "{calls:?}"
    );
    assert_eq!(
        calls
            .iter()
            .filter(|c| c.contains("plugin install"))
            .count(),
        1,
        "{calls:?}"
    );
    assert!(
        calls.contains(&"claude plugin marketplace update vitruvian-desktop-relay-mcp".to_string()),
        "{calls:?}"
    );
    assert!(
        calls.contains(
            &"claude plugin update vitruvian-desktop-relay-mcp@vitruvian-desktop-relay-mcp --scope user".to_string()
        ),
        "{calls:?}"
    );
}

#[test]
fn a_failed_refresh_of_an_installed_plugin_is_said_but_is_not_a_failure() {
    let r = rig("claude-refresh-fails", &["claude"]);
    r.install(Agent::ClaudeCode);
    r.fail_on("plugin update");
    let rep = r.install(Agent::ClaudeCode);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(
        rep.detail.contains("could not refresh the installed copy"),
        "{rep:?}"
    );
}

#[test]
fn claude_install_writes_new_files_when_the_vrelay_path_changes() {
    let r = rig("claude-moved", &["claude"]);
    r.install(Agent::ClaudeCode);
    let mut i = r.inst();
    i.command = r.root.join("elsewhere/vrelay");
    executable(&i.command, "#!/bin/sh\n");
    assert_eq!(
        i.install(&[Agent::ClaudeCode])[0].outcome,
        Outcome::Installed
    );
    assert_server(
        &read_json(&r.claude_dir().join("plugin/.mcp.json")),
        &r.root.join("elsewhere/vrelay"),
    );
}

#[test]
fn claude_install_leaves_a_marketplace_of_the_same_name_from_elsewhere_alone() {
    let r = rig("claude-foreign-market", &["claude"]);
    let checkout = r.checkout_marketplace();
    r.set_markets(json!([{"name": NAME, "path": checkout}]));
    for _ in 0..2 {
        let rep = r.install(Agent::ClaudeCode);
        assert_eq!(rep.outcome, Outcome::Failed, "{rep:?}");
        assert!(
            rep.detail.contains("registered from")
                && rep.detail.contains("was left alone")
                && rep.detail.contains("claude plugin marketplace remove"),
            "{rep:?}"
        );
    }
    // Nothing of theirs was removed, nothing of ours added, nothing written.
    let markets = r.json_state("markets.json");
    assert_eq!(markets.len(), 1, "{markets:?}");
    assert_eq!(markets[0]["path"], checkout.to_str().unwrap());
    assert!(r.json_state("plugins.json").is_empty());
    assert!(!r.claude_dir().exists());
    assert!(
        r.calls()
            .iter()
            .all(|c| c.ends_with("list --json") || !c.starts_with("claude plugin")),
        "{:?}",
        r.calls()
    );
}

#[test]
fn claude_install_does_not_clean_up_the_earlier_name_when_it_refuses() {
    // The refusal comes first: the earlier install's pieces stay too.
    let r = rig("claude-foreign-then-legacy", &["claude"]);
    let checkout = r.checkout_marketplace();
    std::fs::create_dir_all(r.claude_dir()).unwrap();
    put_state(
        &r,
        "markets.json",
        json!([
            {"name": NAME, "path": checkout},
            {"name": OLD, "path": r.claude_dir()}
        ]),
    );
    let rep = r.install(Agent::ClaudeCode);
    assert_eq!(rep.outcome, Outcome::Failed, "{rep:?}");
    assert_eq!(r.json_state("markets.json").len(), 2);
    assert!(
        r.calls().iter().all(|c| !c.contains("remove")),
        "{:?}",
        r.calls()
    );
}

#[test]
fn claude_uninstall_removes_the_plugin_the_marketplace_and_the_folder() {
    let r = rig("claude-uninstall", &["claude"]);
    r.install(Agent::ClaudeCode);
    let rep = r.uninstall(Agent::ClaudeCode);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    assert!(r.json_state("markets.json").is_empty());
    assert!(r.json_state("plugins.json").is_empty());
    assert!(!r.claude_dir().exists());
    assert!(
        !r.data.join("agents").exists(),
        "an empty agents folder is left"
    );
    let again = r.uninstall(Agent::ClaudeCode);
    assert_eq!(again.outcome, Outcome::Skipped, "{again:?}");
    assert_eq!(again.detail, "not installed");
}

#[test]
fn claude_uninstall_leaves_a_marketplace_registered_from_elsewhere() {
    let r = rig("claude-uninstall-foreign", &["claude"]);
    let checkout = r.checkout_marketplace();
    r.set_markets(json!([{"name": NAME, "path": checkout}]));
    std::fs::create_dir_all(r.claude_dir()).unwrap();
    let rep = r.uninstall(Agent::ClaudeCode);
    assert_eq!(rep.outcome, Outcome::Skipped, "{rep:?}");
    assert!(rep.detail.contains("was left alone"), "{rep:?}");
    assert_eq!(r.json_state("markets.json").len(), 1);
    assert!(
        r.calls()
            .iter()
            .all(|c| !c.contains("remove") && !c.contains("uninstall")),
        "{:?}",
        r.calls()
    );
    assert!(checkout.exists());
}

#[test]
fn claude_not_on_path_is_skipped_and_uninstall_only_deletes_vrelays_own_folder() {
    let r = rig("claude-absent", &[]);
    let rep = r.install(Agent::ClaudeCode);
    assert_eq!(
        (rep.outcome, rep.detail.as_str()),
        (Outcome::Skipped, "claude is not on PATH")
    );
    assert!(!r.data.exists());
    assert_eq!(r.uninstall(Agent::ClaudeCode).outcome, Outcome::Skipped);
    std::fs::create_dir_all(r.claude_dir()).unwrap();
    let rep = r.uninstall(Agent::ClaudeCode);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    assert!(rep.detail.contains("claude is not on PATH"));
    assert!(!r.claude_dir().exists());
    assert!(r.calls().is_empty());
}

#[test]
fn a_claude_command_that_fails_is_a_failure_with_claudes_words() {
    let r = rig("claude-fails", &["claude"]);
    r.fail_on("plugin install");
    let rep = r.install(Agent::ClaudeCode);
    assert_eq!(rep.outcome, Outcome::Failed);
    assert!(rep.detail.contains("forced failure"), "{rep:?}");
    r.stop_failing();
    assert_eq!(r.install(Agent::ClaudeCode).outcome, Outcome::Installed);
}

// -------------------------------------------------------- Antigravity

#[test]
fn antigravity_is_skipped_without_agy_or_a_gemini_folder() {
    let r = rig("agy-skip", &[]);
    let rep = r.install(Agent::Antigravity);
    assert_eq!(rep.outcome, Outcome::Skipped, "{rep:?}");
    assert!(!r.home.join(".gemini").exists());
    // A ~/.gemini alone is enough, and so is agy alone.
    std::fs::create_dir_all(r.home.join(".gemini")).unwrap();
    assert_eq!(r.install(Agent::Antigravity).outcome, Outcome::Installed);
    let r2 = rig("agy-skip-2", &["agy"]);
    assert_eq!(r2.install(Agent::Antigravity).outcome, Outcome::Installed);
}

#[test]
fn antigravity_gets_the_plugin_folder_without_the_claude_mcp_file() {
    let r = rig("agy-install", &["agy"]);
    let rep = r.install(Agent::Antigravity);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    let dir = r.antigravity_dir();
    let files = tree(&dir);
    assert_eq!(
        files.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            ".vitruvian-desktop-relay-mcp",
            "mcp_config.json",
            "plugin.json",
            "skills/vrelay-control/SKILL.md",
            "skills/vrelay-setup/SKILL.md"
        ]
    );
    assert_eq!(files["plugin.json"], embedded("plugin.json").as_bytes());
    assert_agy_server(&read_json(&dir.join("mcp_config.json")), &r.cmd);
    // Written directly: no program was run.
    assert!(r.calls().is_empty());
    // Safe to repeat, and a later install writes the new files.
    assert_eq!(r.install(Agent::Antigravity).outcome, Outcome::Installed);
    assert_eq!(tree(&dir), files);
    let mut i = r.inst();
    i.command = r.root.join("elsewhere/vrelay");
    executable(&i.command, "#!/bin/sh\n");
    i.install(&[Agent::Antigravity]);
    assert_agy_server(
        &read_json(&dir.join("mcp_config.json")),
        &r.root.join("elsewhere/vrelay"),
    );
}

#[test]
fn antigravity_never_overwrites_a_folder_that_is_not_this_plugins() {
    for (name, setup) in [
        (
            "other-name",
            Some(json!({"name": "someone-elses"}).to_string()),
        ),
        ("no-manifest", None),
        ("bad-manifest", Some("{not json".to_string())),
    ] {
        let r = rig(&format!("agy-foreign-{name}"), &["agy"]);
        let dir = r.antigravity_dir();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mine.txt"), "keep").unwrap();
        if let Some(m) = &setup {
            std::fs::write(dir.join("plugin.json"), m).unwrap();
        }
        let before = tree(&dir);
        for rep in [
            r.install(Agent::Antigravity),
            r.uninstall(Agent::Antigravity),
        ] {
            assert_eq!(rep.outcome, Outcome::Failed, "{name}: {rep:?}");
            assert!(
                rep.detail.contains("is not a plugin vrelay wrote"),
                "{name}: {rep:?}"
            );
        }
        assert_eq!(tree(&dir), before, "{name}");
    }
}

#[test]
fn antigravity_leaves_a_link_alone() {
    let r = rig("agy-link", &["agy"]);
    let target = r.root.join("checkout/plugin");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("plugin.json"), embedded("plugin.json")).unwrap();
    std::fs::create_dir_all(r.antigravity_dir().parent().unwrap()).unwrap();
    symlink(&target, r.antigravity_dir()).unwrap();
    for rep in [
        r.install(Agent::Antigravity),
        r.uninstall(Agent::Antigravity),
    ] {
        assert_eq!(rep.outcome, Outcome::Failed, "{rep:?}");
        assert!(rep.detail.contains("is a link"), "{rep:?}");
    }
    assert!(std::fs::symlink_metadata(r.antigravity_dir())
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(target.join("plugin.json").exists());
    assert!(
        !target.join("mcp_config.json").exists(),
        "wrote through the link"
    );
}

#[test]
fn antigravity_uninstall_removes_only_its_own_folder() {
    let r = rig("agy-uninstall", &["agy"]);
    assert_eq!(r.uninstall(Agent::Antigravity).outcome, Outcome::Skipped);
    r.install(Agent::Antigravity);
    let sibling = r.antigravity_dir().parent().unwrap().join("other-plugin");
    std::fs::create_dir_all(&sibling).unwrap();
    let rep = r.uninstall(Agent::Antigravity);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    assert!(!r.antigravity_dir().exists());
    assert!(sibling.exists());
}

/// What Antigravity (agy 1.5.x) does with a plugin's tools: each is named
/// `mcp_<plugin>_<server>_<tool>`, and a name over 64 characters is dropped
/// (`agy plugin validate`: "tools with names longer than N characters won't
/// load ... Shorten the plugin or server name"). With the server keyed by the
/// plugin's own name that left four characters for the tool, so every tool of
/// the plugin went missing.
const ANTIGRAVITY_TOOL_NAME_MAX: usize = 64;

/// The tool names `vrelay mcp` lists, from the code that lists them.
fn served_tool_names() -> Vec<String> {
    let names: Vec<String> = crate::mcp::tools()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        names,
        crate::mcp::TOOL_NAMES.to_vec(),
        "tools() and TOOL_NAMES disagree"
    );
    assert!(!names.is_empty());
    names
}

/// Every tool's Antigravity name for a plugin folder's two files, and the
/// ones that are too long.
fn too_long_for_antigravity(plugin_json: &str, mcp_config: &str) -> Vec<String> {
    let plugin = read_json_str(plugin_json)["name"]
        .as_str()
        .unwrap()
        .to_string();
    let config = read_json_str(mcp_config);
    let servers: Vec<&String> = config["mcpServers"].as_object().unwrap().keys().collect();
    assert!(!servers.is_empty(), "no server in the mcp_config.json");
    let mut bad = Vec::new();
    for server in servers {
        for tool in served_tool_names() {
            let full = format!("mcp_{plugin}_{server}_{tool}");
            if full.len() > ANTIGRAVITY_TOOL_NAME_MAX {
                bad.push(format!("{full} ({} characters)", full.len()));
            }
        }
    }
    bad
}

#[test]
fn every_tool_fits_antigravitys_64_character_name_in_the_shipped_plugin_and_in_what_install_writes()
{
    // The folder that ships (and the release tarball holds as it is).
    let bad = too_long_for_antigravity(embedded("plugin.json"), embedded("mcp_config.json"));
    assert!(
        bad.is_empty(),
        "Antigravity drops these tools of the shipped plugin: {bad:?}"
    );
    // What `vrelay agents install` writes into ~/.gemini/config/plugins.
    let r = rig("agy-tool-names", &["agy"]);
    assert_eq!(r.install(Agent::Antigravity).outcome, Outcome::Installed);
    let dir = r.antigravity_dir();
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap();
    let bad = too_long_for_antigravity(&read("plugin.json"), &read("mcp_config.json"));
    assert!(
        bad.is_empty(),
        "Antigravity drops these tools of the installed plugin: {bad:?}"
    );
    // The longest one is what the budget has to hold: say how much room is left.
    let longest = served_tool_names().iter().map(String::len).max().unwrap();
    let plugin = read_json_str(&read("plugin.json"))["name"]
        .as_str()
        .unwrap()
        .len();
    assert!("mcp_".len() + plugin + 1 + "vrelay".len() + 1 + longest <= ANTIGRAVITY_TOOL_NAME_MAX);
    // The check itself sees the old shape: the plugin's own name as the
    // server key is 76 characters for `check_for_update`.
    let old = json!({"mcpServers": {NAME: {"command": "x"}}}).to_string();
    let bad = too_long_for_antigravity(embedded("plugin.json"), &old);
    assert!(
        bad.iter().any(|b| b.contains("check_for_update")),
        "{bad:?}"
    );
}

/// What vrelay 0.1.1 wrote for Antigravity: the server under the plugin's
/// own name, and the marker.
fn write_old_antigravity_folder(r: &Rig, marker: bool) -> PathBuf {
    let dir = r.antigravity_dir();
    std::fs::create_dir_all(dir.join("skills/vrelay-setup")).unwrap();
    std::fs::write(dir.join("plugin.json"), embedded("plugin.json")).unwrap();
    std::fs::write(
        dir.join("mcp_config.json"),
        json!({"mcpServers": {NAME: {"command": r.cmd, "args": ["mcp"]}}}).to_string(),
    )
    .unwrap();
    std::fs::write(dir.join("skills/vrelay-setup/SKILL.md"), "old skill text").unwrap();
    if marker {
        std::fs::write(dir.join(".vitruvian-desktop-relay-mcp"), "").unwrap();
    }
    dir
}

#[test]
fn antigravity_install_rewrites_a_folder_with_the_old_long_server_key_in_place() {
    for marker in [true, false] {
        let r = rig(&format!("agy-upgrade-{marker}"), &["agy"]);
        let dir = write_old_antigravity_folder(&r, marker);
        let rep = r.install(Agent::Antigravity);
        assert_eq!(rep.outcome, Outcome::Installed, "{marker}: {rep:?}");
        // The short key only: not both, and nothing left of the old file.
        assert_agy_server(&read_json(&dir.join("mcp_config.json")), &r.cmd);
        // The folder is a fresh install's, file for file (each rig's vrelay
        // has its own path, so only mcp_config.json differs).
        let fresh = rig(&format!("agy-upgrade-fresh-{marker}"), &["agy"]);
        fresh.install(Agent::Antigravity);
        let (mut got, mut want) = (tree(&dir), tree(&fresh.antigravity_dir()));
        got.remove("mcp_config.json");
        want.remove("mcp_config.json");
        assert_eq!(got, want, "{marker}");
        assert_eq!(
            std::fs::read_to_string(dir.join("skills/vrelay-setup/SKILL.md")).unwrap(),
            embedded("skills/vrelay-setup/SKILL.md")
        );
    }
}

#[test]
fn antigravity_uninstall_removes_a_folder_with_the_old_long_server_key() {
    for marker in [true, false] {
        let r = rig(&format!("agy-old-uninstall-{marker}"), &["agy"]);
        let dir = write_old_antigravity_folder(&r, marker);
        let rep = r.uninstall(Agent::Antigravity);
        assert_eq!(rep.outcome, Outcome::Removed, "{marker}: {rep:?}");
        assert!(!dir.exists(), "{marker}");
    }
}

#[test]
fn antigravity_takes_a_marker_less_folder_with_the_short_key_and_not_one_with_another_servers_entry(
) {
    let r = rig("agy-short-no-marker", &["agy"]);
    let dir = r.antigravity_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("plugin.json"), embedded("plugin.json")).unwrap();
    std::fs::write(
        dir.join("mcp_config.json"),
        json!({"mcpServers": {"vrelay": {"command": r.cmd, "args": ["mcp"]}}}).to_string(),
    )
    .unwrap();
    assert_eq!(r.install(Agent::Antigravity).outcome, Outcome::Installed);
    assert_eq!(r.uninstall(Agent::Antigravity).outcome, Outcome::Removed);
    // A "vrelay" entry that runs something else is not ours.
    let r = rig("agy-short-foreign", &["agy"]);
    let dir = r.antigravity_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("plugin.json"), embedded("plugin.json")).unwrap();
    std::fs::write(
        dir.join("mcp_config.json"),
        json!({"mcpServers": {"vrelay": {"command": "/home/me/other-tool", "args": ["serve"]}}})
            .to_string(),
    )
    .unwrap();
    let before = tree(&dir);
    for rep in [
        r.install(Agent::Antigravity),
        r.uninstall(Agent::Antigravity),
    ] {
        assert_eq!(rep.outcome, Outcome::Failed, "{rep:?}");
    }
    assert_eq!(tree(&dir), before);
}

#[test]
fn the_other_agents_keep_the_plugins_own_name_as_their_server_key() {
    // Only Antigravity's tool names carry the server key, and Claude Code's
    // were checked working with this one: nothing else changes.
    let r = rig("server-keys", &["claude", "codex"]);
    r.install(Agent::ClaudeCode);
    r.install(Agent::Codex);
    for dir in [r.claude_dir().join("plugin"), codex_plugin_dir(&r)] {
        assert_server(&read_json(&dir.join(".mcp.json")), &r.cmd);
    }
    let r = rig("server-key-opencode", &["opencode"]);
    r.install(Agent::OpenCode);
    assert!(r
        .calls()
        .iter()
        .any(|c| c.starts_with(&format!("opencode mcp add --global {NAME} -- "))));
    let r = rig("server-key-desktop", &[]);
    std::fs::create_dir_all(r.desktop_dir()).unwrap();
    r.install(Agent::ClaudeDesktop);
    assert!(read_json(&r.desktop_config())["mcpServers"]
        .get(NAME)
        .is_some());
}

// ------------------------------------------- Gemini CLI: cleanup only
//
// Google deprecated Gemini CLI, so it is not a target. What an earlier
// vrelay installed there is removed; anything else is left alone.

/// An extension as `gemini extensions install` left it from `source`.
fn seed_gemini_extension(r: &Rig, name: &str, source: &Path) -> PathBuf {
    let dir = r.home.join(".gemini/extensions").join(name);
    std::fs::create_dir_all(dir.join("skills/vrelay-setup")).unwrap();
    std::fs::write(
        dir.join("gemini-extension.json"),
        json!({"name": name, "version": "0.1.1"}).to_string(),
    )
    .unwrap();
    std::fs::write(dir.join("skills/vrelay-setup/SKILL.md"), "skill").unwrap();
    std::fs::write(
        dir.join(".gemini-extension-install.json"),
        json!({"source": source, "type": "local"}).to_string(),
    )
    .unwrap();
    dir
}

/// What an earlier vrelay wrote and installed: the source folder, and the
/// extension (under `name`) Gemini CLI copied from it.
fn seed_ours_in_gemini(r: &Rig, names: &[&str]) -> Vec<PathBuf> {
    std::fs::create_dir_all(r.gemini_source()).unwrap();
    std::fs::write(r.gemini_source().join("gemini-extension.json"), "{}").unwrap();
    names
        .iter()
        .map(|n| seed_gemini_extension(r, n, &r.gemini_source()))
        .collect()
}

fn gemini_calls(r: &Rig) -> Vec<String> {
    r.calls_to("gemini")
}

#[test]
fn gemini_cli_is_not_a_target_any_more_and_asking_for_it_says_so() {
    assert!(ALL.iter().all(|a| a.id() != "gemini"));
    assert!(parse_agents("all")
        .unwrap()
        .iter()
        .all(|a| a.id() != "gemini"));
    for list in ["gemini", "claude-code,gemini", " Gemini ", "gemini-cli"] {
        let e = parse_agents(list).unwrap_err();
        assert!(
            e.contains("Gemini CLI is no longer supported"),
            "{list}: {e}"
        );
        assert!(!e.contains("unknown agent"), "{list}: {e}");
    }
    // The command says it too, before anything is touched, and the usage does
    // not offer it.
    let r = rig("gemini-asked-for", &["claude", "gemini"]);
    let exe = || Ok(r.cmd.clone());
    let c = cli(&r, &exe);
    let cmd = r.cmd.to_str().unwrap();
    for a in [
        vec!["install", "--command", cmd, "--agents", "gemini"],
        vec!["uninstall", "--agents=gemini"],
    ] {
        let (res, out) = run_cli(&c, &a);
        let e = res.unwrap_err();
        assert!(e.contains("no longer supported"), "{a:?}: {e}");
        assert!(out.is_empty(), "{out}");
    }
    assert!(r.calls().is_empty() && !r.data.exists());
    let e = run_cli(&c, &["frobnicate"]).0.unwrap_err();
    assert!(!e.to_lowercase().contains("gemini"), "{e}");
    // And installing for it through the installer is a failure with that
    // message, not a quiet install.
    let rep = r.install(Agent::Gemini);
    assert_eq!(rep.outcome, Outcome::Failed, "{rep:?}");
    assert!(rep.detail.contains("no longer supported"), "{rep:?}");
    assert!(r.calls().is_empty());
}

#[test]
fn a_default_install_no_longer_installs_into_gemini_cli() {
    let r = rig("gemini-no-install", &["gemini", "claude", "codex", "agy"]);
    let exe = || Ok(r.cmd.clone());
    let c = cli(&r, &exe);
    let (res, out) = run_cli(&c, &["install", "--command", r.cmd.to_str().unwrap()]);
    assert!(res.is_ok(), "{res:?}\n{out}");
    // Nothing for it: no call to gemini, no extension, no source folder, and
    // no line about it in the output.
    assert!(gemini_calls(&r).is_empty(), "{:?}", r.calls());
    assert!(!r.home.join(".gemini/extensions").exists());
    assert!(!r.gemini_source().exists());
    assert!(!out.contains("Gemini"), "{out}");
}

#[test]
fn install_removes_a_gemini_cli_extension_vrelay_installed_under_either_name_and_says_so() {
    let r = rig("gemini-cleanup", &["gemini", "claude"]);
    let dirs = seed_ours_in_gemini(&r, &[NAME, OLD]);
    let other = r.home.join(".gemini/extensions/someone-elses");
    std::fs::create_dir_all(&other).unwrap();
    let exe = || Ok(r.cmd.clone());
    let c = cli(&r, &exe);
    let (res, out) = run_cli(&c, &["install", "--command", r.cmd.to_str().unwrap()]);
    assert!(res.is_ok(), "{res:?}\n{out}");
    assert!(out.contains("Gemini CLI   removed"), "{out}");
    assert!(out.contains("no longer supported"), "{out}");
    for d in &dirs {
        assert!(!d.exists(), "{}", d.display());
    }
    assert!(!r.gemini_source().exists());
    assert!(
        other.exists(),
        "an extension that is not vrelay's was touched"
    );
    // Through Gemini's own command, once for each name, and no install.
    let calls = gemini_calls(&r);
    assert_eq!(
        calls,
        [
            format!("gemini extensions uninstall {OLD}"),
            format!("gemini extensions uninstall {NAME}")
        ]
    );
    // Said again on the next run? No: it is gone, so the output is quiet.
    let (res, out) = run_cli(&c, &["install", "--command", r.cmd.to_str().unwrap()]);
    assert!(res.is_ok() && !out.contains("Gemini"), "{res:?}\n{out}");
    // The log records it.
    let log = std::fs::read_to_string(r.root.join("logs/agents.log")).unwrap();
    assert!(log.contains("gemini removed"), "{log}");
}

#[test]
fn install_leaves_a_gemini_cli_extension_vrelay_did_not_install_and_reports_it_without_failing() {
    let make: [(&str, Setup); 3] = [
        ("other-source", |r| {
            seed_gemini_extension(r, NAME, Path::new("/somewhere/else"));
            seed_gemini_extension(r, OLD, Path::new("/somewhere/else"));
        }),
        ("no-record", |r| {
            for n in [NAME, OLD] {
                let d = r.home.join(".gemini/extensions").join(n);
                std::fs::create_dir_all(&d).unwrap();
                std::fs::write(d.join("gemini-extension.json"), "{}").unwrap();
            }
        }),
        ("link", |r| {
            let target = r.root.join("checkout/plugin");
            std::fs::create_dir_all(&target).unwrap();
            std::fs::create_dir_all(r.home.join(".gemini/extensions")).unwrap();
            symlink(&target, r.home.join(".gemini/extensions").join(NAME)).unwrap();
        }),
    ];
    for (name, setup) in make {
        let r = rig(&format!("gemini-foreign-{name}"), &["gemini", "claude"]);
        setup(&r);
        // (Antigravity, with a ~/.gemini there, writes beside it.)
        let extensions = r.home.join(".gemini/extensions");
        let before = tree(&extensions);
        let exe = || Ok(r.cmd.clone());
        let c = cli(&r, &exe);
        let (res, out) = run_cli(&c, &["install", "--command", r.cmd.to_str().unwrap()]);
        assert!(res.is_ok(), "{name}: {res:?}\n{out}");
        let line = out
            .lines()
            .find(|l| l.contains("Gemini CLI"))
            .unwrap_or_else(|| panic!("{name}: not reported\n{out}"));
        assert!(line.contains("skipped"), "{name}: {line}");
        assert!(line.contains("left alone"), "{name}: {line}");
        assert_eq!(tree(&extensions), before, "{name}");
        assert!(gemini_calls(&r).is_empty(), "{name}: {:?}", r.calls());
    }
    // Ours and a foreign one together: ours goes, the other stays, both said.
    let r = rig("gemini-mixed", &["gemini"]);
    let ours = seed_ours_in_gemini(&r, &[OLD]);
    let foreign = seed_gemini_extension(&r, NAME, Path::new("/somewhere/else"));
    let exe = || Ok(r.cmd.clone());
    let c = cli(&r, &exe);
    let (res, out) = run_cli(&c, &["install", "--command", r.cmd.to_str().unwrap()]);
    assert!(res.is_ok(), "{res:?}\n{out}");
    assert!(!ours[0].exists() && foreign.is_dir());
    assert!(out.contains("Gemini CLI   removed"), "{out}");
    assert!(out.contains("left alone"), "{out}");
}

#[test]
fn the_cleanup_works_without_gemini_on_path_and_says_it_left_gemini_alone() {
    let r = rig("gemini-cleanup-no-binary", &["claude"]);
    let dirs = seed_ours_in_gemini(&r, &[NAME]);
    let exe = || Ok(r.cmd.clone());
    let c = cli(&r, &exe);
    let (res, out) = run_cli(&c, &["install", "--command", r.cmd.to_str().unwrap()]);
    assert!(res.is_ok(), "{res:?}\n{out}");
    assert!(!dirs[0].exists() && !r.gemini_source().exists());
    assert!(out.contains("Gemini CLI   removed"), "{out}");
    assert!(out.contains("gemini is not on PATH"), "{out}");
    // Nothing to clean and no gemini: no line, and nothing created.
    let r = rig("gemini-nothing", &["claude"]);
    let exe = || Ok(r.cmd.clone());
    let c = cli(&r, &exe);
    let (res, out) = run_cli(&c, &["install", "--command", r.cmd.to_str().unwrap()]);
    assert!(res.is_ok() && !out.contains("Gemini"), "{res:?}\n{out}");
    assert!(!r.home.join(".gemini").exists());
}

#[test]
fn a_named_list_does_not_touch_gemini_cli_and_the_default_uninstall_still_removes_ours() {
    let r = rig("gemini-named", &["gemini", "codex"]);
    let dirs = seed_ours_in_gemini(&r, &[NAME]);
    let exe = || Ok(r.cmd.clone());
    let c = cli(&r, &exe);
    for a in [
        vec![
            "install",
            "--command",
            r.cmd.to_str().unwrap(),
            "--agents",
            "codex",
        ],
        vec!["uninstall", "--agents", "codex"],
    ] {
        let (res, out) = run_cli(&c, &a);
        assert!(res.is_ok(), "{a:?}: {res:?}\n{out}");
        assert!(!out.contains("Gemini"), "{a:?}: {out}");
        assert!(dirs[0].is_dir(), "{a:?}");
    }
    assert!(gemini_calls(&r).is_empty());
    // Uninstall with no list removes it, through Gemini's own command.
    let (res, out) = run_cli(&c, &["uninstall"]);
    assert!(res.is_ok(), "{res:?}\n{out}");
    assert!(out.contains("Gemini CLI   removed"), "{out}");
    assert!(!dirs[0].exists() && !r.gemini_source().exists());
    assert_eq!(
        gemini_calls(&r),
        [format!("gemini extensions uninstall {NAME}")]
    );
    // A foreign one stays on uninstall, and is reported.
    let r = rig("gemini-uninstall-foreign", &["gemini"]);
    let foreign = seed_gemini_extension(&r, NAME, Path::new("/somewhere/else"));
    let exe = || Ok(r.cmd.clone());
    let c = cli(&r, &exe);
    let (res, out) = run_cli(&c, &["uninstall"]);
    assert!(res.is_ok(), "{res:?}\n{out}");
    assert!(foreign.is_dir());
    assert!(out.contains("left alone"), "{out}");
    assert!(gemini_calls(&r).is_empty());
}

#[test]
fn a_gemini_command_that_fails_in_the_cleanup_is_said_and_does_not_stop_the_install() {
    let r = rig("gemini-cleanup-fails", &["gemini", "claude"]);
    let dirs = seed_ours_in_gemini(&r, &[NAME]);
    r.fail_on("extensions uninstall");
    let exe = || Ok(r.cmd.clone());
    let c = cli(&r, &exe);
    let (res, out) = run_cli(&c, &["install", "--command", r.cmd.to_str().unwrap()]);
    assert!(res.is_ok(), "{res:?}\n{out}");
    assert!(out.contains("Claude Code  installed"), "{out}");
    assert!(out.contains("forced failure"), "{out}");
    assert!(dirs[0].is_dir());
    // Run again once it works.
    r.stop_failing();
    let (res, out) = run_cli(&c, &["install", "--command", r.cmd.to_str().unwrap()]);
    assert!(res.is_ok() && out.contains("Gemini CLI   removed"), "{out}");
    assert!(!dirs[0].exists());
}

const OPENCODE_CONFIG: &str = r#"{
  // My OpenCode settings.
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    // A remote server, with a comment.
    "pagerduty": {
      "type": "remote",
      "url": "https://mcp.example.com/mcp" // trailing note
    }
  },
  /* my theme */
  "theme": "dark"
}
"#;

fn skills_dir(r: &Rig) -> PathBuf {
    r.opencode_dir().join("skills")
}

#[test]
fn opencode_install_adds_the_server_with_opencodes_command_and_writes_the_skills() {
    let r = rig("opencode-install", &["opencode"]);
    let rep = r.install(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert_eq!(
        r.calls(),
        [format!(
            "opencode mcp add --global vitruvian-desktop-relay-mcp -- {} mcp",
            r.cmd.display()
        )]
    );
    let config = std::fs::read_to_string(r.opencode_dir().join("opencode.jsonc")).unwrap();
    assert!(config.contains(r.cmd.to_str().unwrap()), "{config}");
    for s in ["vrelay-setup", "vrelay-control"] {
        let d = skills_dir(&r).join(s);
        assert_eq!(
            std::fs::read_to_string(d.join("SKILL.md")).unwrap(),
            embedded(&format!("skills/{s}/SKILL.md"))
        );
        assert!(
            d.join(".vitruvian-desktop-relay-mcp").is_file(),
            "no marker in {s}"
        );
    }
    // Safe to repeat.
    let files = tree(&r.opencode_dir());
    assert_eq!(r.install(Agent::OpenCode).outcome, Outcome::Installed);
    assert_eq!(tree(&r.opencode_dir()), files);
}

#[test]
fn opencode_uses_xdg_config_home_when_it_is_set() {
    let r = rig_with("opencode-xdg", &["opencode"], Some("xdg"));
    assert_eq!(r.install(Agent::OpenCode).outcome, Outcome::Installed);
    assert!(r
        .root
        .join("xdg/opencode/skills/vrelay-setup/SKILL.md")
        .is_file());
    assert!(r.root.join("xdg/opencode/opencode.jsonc").is_file());
    assert!(!r.home.join(".config").exists());
    // The command it ran saw that same folder.
    assert!(
        r.raw_calls()[0].contains(&format!("XDG={}", r.root.join("xdg").display())),
        "{:?}",
        r.raw_calls()
    );
    assert_eq!(r.uninstall(Agent::OpenCode).outcome, Outcome::Removed);
    assert!(!r.root.join("xdg/opencode/skills/vrelay-setup").exists());
}

#[test]
fn opencode_refuses_a_foreign_skill_folder_before_changing_anything() {
    let r = rig("opencode-foreign-skill", &["opencode"]);
    let mine = skills_dir(&r).join("vrelay-control");
    std::fs::create_dir_all(&mine).unwrap();
    std::fs::write(mine.join("SKILL.md"), "someone else's skill").unwrap();
    let rep = r.install(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Failed, "{rep:?}");
    assert!(rep.detail.contains("is not this plugin's skill"), "{rep:?}");
    assert_eq!(
        std::fs::read_to_string(mine.join("SKILL.md")).unwrap(),
        "someone else's skill"
    );
    // Nothing else was done either: not even `opencode mcp add`.
    assert!(r.calls().is_empty(), "{:?}", r.calls());
    assert!(!skills_dir(&r).join("vrelay-setup").exists());
}

#[test]
fn opencode_install_removes_skills_an_earlier_version_shipped_and_only_those() {
    let r = rig("opencode-stale", &["opencode"]);
    r.install(Agent::OpenCode);
    let old = skills_dir(&r).join("vrelay-old");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join(".vitruvian-desktop-relay-mcp"), "").unwrap();
    let theirs = skills_dir(&r).join("their-skill");
    std::fs::create_dir_all(&theirs).unwrap();
    let rep = r.install(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(
        rep.detail.contains("removed old skills vrelay-old"),
        "{rep:?}"
    );
    assert!(!old.exists());
    assert!(theirs.exists());
}

#[test]
fn opencode_accepts_a_link_to_this_plugins_skill_in_a_checkout() {
    let r = rig("opencode-link", &["opencode"]);
    let target = r
        .root
        .join("checkout/apps/suites/vitruvian-relay/connector/plugin/skills/vrelay-setup");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("SKILL.md"), "checkout copy").unwrap();
    std::fs::create_dir_all(skills_dir(&r)).unwrap();
    symlink(&target, skills_dir(&r).join("vrelay-setup")).unwrap();
    let rep = r.install(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    // The link is replaced by a real folder; the checkout is untouched.
    let now = skills_dir(&r).join("vrelay-setup");
    assert!(!std::fs::symlink_metadata(&now)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(
        std::fs::read_to_string(target.join("SKILL.md")).unwrap(),
        "checkout copy"
    );
    // A link to something else is not ours.
    let r2 = rig("opencode-link-foreign", &["opencode"]);
    let other = r2.root.join("elsewhere/vrelay-setup");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::create_dir_all(skills_dir(&r2)).unwrap();
    symlink(&other, skills_dir(&r2).join("vrelay-setup")).unwrap();
    assert_eq!(r2.install(Agent::OpenCode).outcome, Outcome::Failed);
    assert!(r2.calls().is_empty());
}

#[test]
fn opencode_uninstall_removes_the_entry_and_every_comment_of_the_person_stays() {
    let r = rig("opencode-comments", &["opencode"]);
    std::fs::create_dir_all(r.opencode_dir()).unwrap();
    let config = r.opencode_dir().join("opencode.jsonc");
    std::fs::write(&config, OPENCODE_CONFIG).unwrap();
    let rep = r.install(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    let with_entry = std::fs::read_to_string(&config).unwrap();
    assert!(
        with_entry.contains("vitruvian-desktop-relay-mcp")
            && with_entry.contains("// My OpenCode settings.")
    );
    let rep = r.uninstall(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    assert!(rep.detail.contains("MCP server in"), "{rep:?}");
    // Byte for byte what the person had.
    assert_eq!(std::fs::read_to_string(&config).unwrap(), OPENCODE_CONFIG);
    assert!(!skills_dir(&r).join("vrelay-setup").exists());
    assert_eq!(r.uninstall(Agent::OpenCode).outcome, Outcome::Skipped);
}

#[test]
fn opencode_uninstall_finds_the_entry_under_mcp_servers_too_and_in_a_plain_json_file() {
    let r = rig("opencode-servers", &["opencode"]);
    std::fs::create_dir_all(r.opencode_dir()).unwrap();
    let config = r.opencode_dir().join("opencode.json");
    std::fs::write(
        &config,
        "{\n  \"mcp\": {\n    \"servers\": {\n      \"vitruvian-desktop-relay-mcp\": {\"type\": \"local\", \"command\": [\"/opt/vrelay\", \"mcp\"]},\n      \"keep\": {\"type\": \"local\"}\n    }\n  }\n}\n",
    )
    .unwrap();
    let rep = r.uninstall(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    assert_eq!(
        std::fs::read_to_string(&config).unwrap(),
        "{\n  \"mcp\": {\n    \"servers\": {\n      \"keep\": {\"type\": \"local\"}\n    }\n  }\n}\n"
    );
}

#[test]
fn opencode_uninstall_edits_a_linked_config_where_it_points() {
    let r = rig("opencode-linked", &["opencode"]);
    std::fs::create_dir_all(r.opencode_dir()).unwrap();
    let dotfiles = r.root.join("dotfiles/opencode.jsonc");
    std::fs::create_dir_all(dotfiles.parent().unwrap()).unwrap();
    std::fs::write(&dotfiles, OPENCODE_CONFIG).unwrap();
    std::fs::set_permissions(&dotfiles, std::fs::Permissions::from_mode(0o640)).unwrap();
    let link = r.opencode_dir().join("opencode.jsonc");
    symlink(&dotfiles, &link).unwrap();
    r.install(Agent::OpenCode);
    assert!(std::fs::read_to_string(&dotfiles)
        .unwrap()
        .contains("vitruvian-desktop-relay-mcp"));
    r.uninstall(Agent::OpenCode);
    // Still a link, the target edited, its mode kept.
    assert!(std::fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(std::fs::read_to_string(&dotfiles).unwrap(), OPENCODE_CONFIG);
    assert_eq!(
        std::fs::metadata(&dotfiles).unwrap().permissions().mode() & 0o777,
        0o640
    );
}

#[test]
fn opencode_uninstall_checks_every_skill_before_touching_the_config() {
    let r = rig("opencode-uninstall-foreign", &["opencode"]);
    r.install(Agent::OpenCode);
    let config = r.opencode_dir().join("opencode.jsonc");
    let before = std::fs::read_to_string(&config).unwrap();
    // One of the two skill folders stops being this plugin's.
    std::fs::remove_file(skills_dir(&r).join("vrelay-control/.vitruvian-desktop-relay-mcp"))
        .unwrap();
    let rep = r.uninstall(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Failed, "{rep:?}");
    assert!(rep.detail.contains("is not this plugin's skill"), "{rep:?}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
    assert!(
        skills_dir(&r).join("vrelay-setup/SKILL.md").exists(),
        "deleted a skill before checking all"
    );
}

#[test]
fn opencode_uninstall_of_a_config_it_cannot_edit_says_so_and_leaves_it() {
    let r = rig("opencode-unreadable", &["opencode"]);
    std::fs::create_dir_all(r.opencode_dir()).unwrap();
    let config = r.opencode_dir().join("opencode.jsonc");
    std::fs::write(&config, "{\"mcp\": {\"vitruvian-desktop-relay-mcp\": ").unwrap();
    let rep = r.uninstall(Agent::OpenCode);
    // Failed, naming the file: the command exits non-zero.
    assert_eq!(rep.outcome, Outcome::Failed, "{rep:?}");
    assert!(
        rep.detail.contains(&config.display().to_string()) && rep.detail.contains("Fix that file"),
        "{rep:?}"
    );
    assert_eq!(
        std::fs::read_to_string(&config).unwrap(),
        "{\"mcp\": {\"vitruvian-desktop-relay-mcp\": "
    );
}

#[test]
fn opencode_not_on_path_is_skipped() {
    let r = rig("opencode-absent", &[]);
    let rep = r.install(Agent::OpenCode);
    assert_eq!(
        (rep.outcome, rep.detail.as_str()),
        (Outcome::Skipped, "opencode is not on PATH")
    );
    assert!(!r.opencode_dir().exists());
}

// ------------------------------------------------------- across agents

#[test]
fn a_full_install_and_uninstall_never_reaches_launchd_and_runs_everything_as_the_scratch_home() {
    let r = rig("everything", &["claude", "opencode", "agy", "codex"]);
    std::fs::create_dir_all(r.desktop_dir()).unwrap();
    let reports = r.inst().install(&ALL);
    assert!(
        reports.iter().all(|x| x.outcome == Outcome::Installed),
        "{reports:?}"
    );
    let reports = r.inst().uninstall(&ALL);
    assert!(
        reports.iter().all(|x| x.outcome == Outcome::Removed),
        "{reports:?}"
    );
    assert!(
        !r.state().join("launchctl-called").exists(),
        "something called launchctl"
    );
    assert!(r.calls_to("launchctl").is_empty());
    let home = format!("HOME={}", r.home.display());
    assert!(!r.raw_calls().is_empty());
    for l in r.raw_calls() {
        assert!(l.contains(&home), "{l}");
    }
    // And it all went away: no vrelay folder, no extension, no plugin.
    assert!(!r.data.join("agents").exists());
    assert!(!r.antigravity_dir().exists());
    assert!(r.json_state("plugins.json").is_empty() && r.json_state("markets.json").is_empty());
    assert!(r.json_state("cplugins.json").is_empty() && r.json_state("cmarkets.json").is_empty());
    assert!(!r.codex_dir().exists());
}

#[test]
fn one_agent_failing_does_not_stop_the_others() {
    let r = rig("one-fails", &["claude", "opencode", "agy", "codex"]);
    std::fs::create_dir_all(r.desktop_dir()).unwrap();
    r.fail_on("plugin install");
    let reports = r.inst().install(&ALL);
    let outcomes: Vec<Outcome> = reports.iter().map(|x| x.outcome).collect();
    assert_eq!(
        outcomes,
        [
            Outcome::Failed,
            Outcome::Installed,
            Outcome::Installed,
            Outcome::Installed,
            Outcome::Installed
        ]
    );
    assert_eq!(
        reports.iter().map(|x| x.agent).collect::<Vec<_>>(),
        ALL.to_vec()
    );
}

// ------------------------------------------------- the command to run

fn exe_at(p: &Path) -> PathBuf {
    executable(p, "#!/bin/sh\n");
    p.to_path_buf()
}

#[test]
fn a_vrelay_in_a_temporary_folder_is_refused_even_when_named_on_purpose() {
    let root = test_dir("command-temp");
    let exe = exe_at(&root.join("vrelay"));
    let refused = install_command(None, &|| Ok(exe.clone()), &system_temp_roots()).unwrap_err();
    assert!(refused.contains("build or temporary folder"), "{refused}");
    // Named on purpose, it is refused too: --command is for where vrelay is
    // installed, not a way round the check.
    let named = install_command(
        Some(exe.to_str().unwrap()),
        &|| unreachable!(),
        &system_temp_roots(),
    )
    .unwrap_err();
    assert!(named.contains("build or temporary folder"), "{named}");
    for build in [
        "bazel-bin/apps/x/vrelay",
        "x/execroot/_main/vrelay",
        "x/vrelay.runfiles/_main/vrelay",
        "x/target/debug/vrelay",
        "x/target/release/vrelay",
    ] {
        let at = exe_at(&root.join(build));
        let err = install_command(Some(at.to_str().unwrap()), &|| unreachable!(), &[]).unwrap_err();
        assert!(err.contains("build or temporary folder"), "{build}: {err}");
    }
    // A path that is not temporary is taken as it is, named or not.
    let kept = install_command(None, &|| Ok(exe.clone()), &[PathBuf::from("/nowhere")]).unwrap();
    assert_eq!(kept, exe);
    let kept = install_command(
        Some(exe.to_str().unwrap()),
        &|| unreachable!(),
        &[PathBuf::from("/nowhere")],
    )
    .unwrap();
    assert_eq!(kept, exe);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_command_must_be_an_executable_file() {
    let root = test_dir("command-kind");
    std::fs::create_dir_all(&root).unwrap();
    let plain = root.join("plain");
    std::fs::write(&plain, "x").unwrap();
    for bad in [
        plain.to_str().unwrap(),
        root.to_str().unwrap(),
        root.join("missing").to_str().unwrap(),
    ] {
        assert!(
            install_command(Some(bad), &|| unreachable!(), &[]).is_err(),
            "{bad}"
        );
    }
    assert!(
        install_command(None, &|| Err(std::io::Error::other("no exe")), &[])
            .unwrap_err()
            .contains("--command")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn each_kind_of_build_or_temporary_folder_is_recognised_by_itself() {
    let none: [PathBuf; 0] = [];
    for p in [
        "/w/bazel-out/darwin_arm64-opt/bin/apps/vrelay",
        "/w/bazel-bin/apps/suites/vitruvian-relay/connector/vrelay",
        "/w/bazel-vitruvian-core/x/vrelay",
        "/private/var/tmp/_bazel_me/abc/execroot/_main/vrelay",
        "/x/_bazel_me/vrelay",
        "/x/execroot/_main/vrelay",
        "/x/vrelay.runfiles/_main/vrelay",
        "/w/target/debug/vrelay",
        "/w/target/release/vrelay",
    ] {
        assert!(looks_temporary(Path::new(p), &none), "{p}");
    }
    for p in [
        "/Users/me/.local/share/vrelay/vrelay",
        "/opt/homebrew/bin/vrelay",
        "/Users/me/target/notes/vrelay",
        "/Users/me/bazel/vrelay",
        "/Users/me/targets/debug/vrelay",
    ] {
        assert!(!looks_temporary(Path::new(p), &none), "{p}");
    }
    // A temporary root: whole path parts, so a sibling that only starts the
    // same way is not inside it.
    let roots = [PathBuf::from("/tmp"), PathBuf::from("/var/folders")];
    assert!(looks_temporary(Path::new("/tmp/x/vrelay"), &roots));
    assert!(looks_temporary(
        Path::new("/var/folders/ab/cd/T/vrelay"),
        &roots
    ));
    assert!(!looks_temporary(Path::new("/tmpfoo/vrelay"), &roots));
    assert!(!looks_temporary(Path::new("/tmp/x/vrelay"), &none));
    // This machine's own list names the usual ones.
    let sys = system_temp_roots();
    for t in [
        "/tmp",
        "/private/tmp",
        "/var/folders",
        "/private/var/folders",
    ] {
        assert!(sys.contains(&PathBuf::from(t)), "{t}");
    }
}

#[test]
fn a_link_into_a_build_folder_is_seen_through() {
    let root = test_dir("command-link");
    let real = exe_at(&root.join("bazel-out/bin/vrelay"));
    let nice = root.join("nice");
    std::fs::create_dir_all(&nice).unwrap();
    symlink(&real, nice.join("vrelay")).unwrap();
    // Neither path is under a temporary root; the link's target is a build folder.
    assert!(looks_temporary(&nice.join("vrelay"), &[]));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn xdg_config_home_must_be_absolute() {
    assert_eq!(
        xdg_config_home(Some("/x/cfg")),
        Some(PathBuf::from("/x/cfg"))
    );
    assert_eq!(xdg_config_home(Some("cfg")), None);
    assert_eq!(xdg_config_home(Some("")), None);
    assert_eq!(xdg_config_home(None), None);
}

// ---------------------------------------------------------- the command

fn cli<'a>(r: &'a Rig, exe: &'a dyn Fn() -> std::io::Result<PathBuf>) -> Cli<'a> {
    Cli {
        home: r.home.clone(),
        config_home: r.config_home.clone(),
        data_dir: r.data.clone(),
        log_dir: r.root.join("logs"),
        executable: exe,
        temp_roots: vec![],
        run: &r.run,
        look_path: &*r.look,
        now: 1_700_000_000,
    }
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

fn run_cli(c: &Cli, a: &[&str]) -> (crate::Result<()>, String) {
    let mut out = Vec::new();
    let r = c.run(&args(a), &mut out);
    (r, String::from_utf8(out).unwrap())
}

#[test]
fn the_command_installs_and_uninstalls_and_says_what_it_did() {
    let r = rig("cli-basic", &["claude", "agy"]);
    let exe = || Ok(r.cmd.clone());
    let c = cli(&r, &exe);
    let cmd = r.cmd.to_str().unwrap();
    let (res, out) = run_cli(
        &c,
        &[
            "install",
            "--command",
            cmd,
            "--agents",
            "claude-code,antigravity",
        ],
    );
    assert!(res.is_ok(), "{res:?}\n{out}");
    assert!(
        out.contains(&format!("Setting up agents to run {cmd} mcp")),
        "{out}"
    );
    assert!(out.contains("Claude Code  installed"), "{out}");
    assert!(out.contains("Antigravity  installed"), "{out}");
    assert!(out.contains("Restart open agent sessions"), "{out}");
    assert!(out.contains("vrelay login"), "{out}");
    // The others were not asked for.
    assert!(!out.contains("OpenCode") && !out.contains("Codex"), "{out}");
    let (res, out) = run_cli(&c, &["uninstall", "--agents=claude-code,antigravity"]);
    assert!(res.is_ok(), "{res:?}\n{out}");
    assert!(out.contains("Claude Code  removed"), "{out}");
    assert!(!out.contains("vrelay login"), "{out}");
    assert!(!r.claude_dir().exists() && !r.antigravity_dir().exists());
}

#[test]
fn the_command_without_a_flag_uses_the_running_vrelay() {
    let r = rig("cli-default-cmd", &["opencode"]);
    // A vrelay somewhere permanent (not under a temporary folder).
    let exe = || Ok(PathBuf::from("/usr/bin/true"));
    let mut c = cli(&r, &exe);
    c.temp_roots = vec![];
    let (res, out) = run_cli(&c, &["install", "--agents", "opencode"]);
    assert!(res.is_ok(), "{res:?}\n{out}");
    assert!(
        out.contains("Setting up agents to run /usr/bin/true mcp"),
        "{out}"
    );
    assert!(
        r.calls()[0].contains("-- /usr/bin/true mcp"),
        "{:?}",
        r.calls()
    );
}

#[test]
fn the_command_refuses_a_temporary_vrelay_before_touching_any_agent() {
    let r = rig("cli-temp", &["claude", "agy", "opencode"]);
    // r.cmd is under the scratch (temporary) root.
    let exe = || Ok(r.cmd.clone());
    let mut c = cli(&r, &exe);
    c.temp_roots = system_temp_roots();
    // Named or not: `--command` is no way round it.
    let cmd = r.cmd.to_str().unwrap();
    for args in [vec!["install"], vec!["install", "--command", cmd]] {
        let (res, out) = run_cli(&c, &args);
        assert!(res.unwrap_err().contains("build or temporary folder"));
        assert!(out.is_empty(), "{out}");
        assert!(r.calls().is_empty());
        assert!(!r.data.exists() && !r.home.join(".config").exists());
    }
}

#[test]
fn the_command_exits_with_an_error_when_an_agent_fails_but_still_does_the_rest() {
    let r = rig("cli-fail", &["claude", "agy"]);
    r.fail_on("plugin install");
    let exe = || Ok(r.cmd.clone());
    let c = cli(&r, &exe);
    let cmd = r.cmd.to_str().unwrap();
    let (res, out) = run_cli(
        &c,
        &[
            "install",
            "--command",
            cmd,
            "--agents",
            "claude-code,antigravity",
        ],
    );
    assert_eq!(res.unwrap_err(), "1 of 2 agents failed; see above");
    assert!(out.contains("Claude Code  failed"), "{out}");
    assert!(out.contains("Antigravity  installed"), "{out}");
    assert!(r.antigravity_dir().exists());
    // A line of the log says so, with the reason.
    let log = std::fs::read_to_string(r.root.join("logs/agents.log")).unwrap();
    assert!(
        log.starts_with(
            "2023-11-14T22:13:20Z install: claude-code failed, antigravity installed ["
        ),
        "{log}"
    );
    assert!(log.contains("claude-code: "), "{log}");
    assert_eq!(log.lines().count(), 1);
    let mode = std::fs::metadata(r.root.join("logs/agents.log"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn the_command_checks_its_arguments() {
    let r = rig("cli-args", &["claude"]);
    let exe = || Ok(r.cmd.clone());
    let c = cli(&r, &exe);
    for bad in [
        &[][..],
        &["frobnicate"],
        &["install", "extra"],
        &["install", "--agents"],
        &["install", "--agents", "emacs"],
        &["install", "--command"],
        &["install", "--nope"],
        // Uninstall takes no --command: it removes what is there, whoever wrote it.
        &["uninstall", "--command", "/bin/true"],
    ] {
        let (res, out) = run_cli(&c, bad);
        assert!(res.is_err(), "{bad:?} was accepted");
        assert!(out.is_empty(), "{bad:?}: {out}");
    }
    assert!(r.calls().is_empty());
}

#[test]
fn append_log_rotates_and_keeps_a_line_a_line() {
    let dir = test_dir("agents-log");
    append_log(&dir, 0, "one\ntwo\u{1b}[0m").unwrap();
    let text = std::fs::read_to_string(dir.join("agents.log")).unwrap();
    assert_eq!(text, "1970-01-01T00:00:00Z one two [0m\n");
    std::fs::write(dir.join("agents.log"), vec![b'x'; 300 * 1024]).unwrap();
    append_log(&dir, 1, "fresh").unwrap();
    assert!(dir.join("agents.log.1").exists());
    assert_eq!(
        std::fs::read_to_string(dir.join("agents.log"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// -------------------------------------------------------------- the .mcpb

#[test]
fn the_claude_desktop_extension_manifest_agrees_with_the_rest() {
    let dir = runfile("plugin/claude-desktop");
    let m = read_json(&dir.join("manifest.json"));
    // The spec (anthropics/mcpb MANIFEST.md, 0.3): these are its required
    // fields, and a binary server's.
    assert_eq!(m["manifest_version"], "0.3");
    assert_eq!(m["name"], NAME);
    assert_eq!(m["version"], crate::version::VERSION);
    assert_eq!(
        m["description"],
        read_json_str(embedded("plugin.json"))["description"]
    );
    assert!(m["author"]["name"].as_str().is_some_and(|n| !n.is_empty()));
    assert_eq!(m["server"]["type"], "binary");
    let entry = m["server"]["entry_point"].as_str().unwrap();
    assert!(dir.join(entry).is_file(), "no {entry} in the extension");
    assert_eq!(m["server"]["mcp_config"]["command"], "/bin/sh");
    assert_eq!(
        m["server"]["mcp_config"]["args"],
        json!([format!("${{__dirname}}/{entry}")])
    );
    // It documents the same tools the server has, and no more.
    let tools: Vec<&str> = m["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(tools, crate::mcp::TOOL_NAMES);
    assert!(m["tools"]
        .as_array()
        .unwrap()
        .iter()
        .all(|t| t["description"].as_str().is_some_and(|d| !d.is_empty())));
    assert_eq!(m["compatibility"]["platforms"], json!(["darwin"]));
    // Nothing for the person to fill in: it must not ask for a secret.
    assert!(m.get("user_config").is_none());
}

/// The launcher's commands as words, with `;` and line breaks both being the
/// separator (the formatter puts the `{ ...; }` group on several lines).
fn words(script: &str) -> Vec<String> {
    script
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
        .replace(';', " ")
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

#[test]
fn the_extensions_launcher_is_the_command_every_other_manifest_runs() {
    let shipped = read_json_str(embedded(".mcp.json"))["mcpServers"][NAME]["args"][1]
        .as_str()
        .unwrap()
        .to_string();
    let launcher =
        std::fs::read_to_string(runfile("plugin/claude-desktop/server/launch.sh")).unwrap();
    assert_eq!(words(&launcher), words(&shipped));
    // (and that is not an empty comparison)
    assert!(words(&shipped).len() > 15);
}

#[test]
fn the_extensions_launcher_runs_the_installed_vrelay_or_says_how_to_get_it() {
    let launcher = runfile("plugin/claude-desktop/server/launch.sh");
    let run = |home: &Path, path: &str| {
        let out = std::process::Command::new("/bin/sh")
            .arg(&launcher)
            .env_clear()
            .env("HOME", home)
            .env("PATH", path)
            .output()
            .unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).to_string(),
            String::from_utf8_lossy(&out.stderr).to_string(),
        )
    };
    let r = rig("launcher", &[]);
    let (code, out, err) = run(&r.home, r.bin.to_str().unwrap());
    assert_eq!(code, 127, "{out}{err}");
    assert!(out.is_empty());
    assert!(
        err.contains("the vrelay connector is not installed")
            && err.contains("#install-and-remove"),
        "{err}"
    );
    executable(
        &r.home.join(".local/share/vrelay/vrelay"),
        "#!/bin/sh\necho installed \"$@\"\n",
    );
    let (code, out, _) = run(&r.home, r.bin.to_str().unwrap());
    assert_eq!((code, out.as_str()), (0, "installed mcp\n"));
}

// ------------------------------------------------------------------ Codex

fn codex_plugin_dir(r: &Rig) -> PathBuf {
    r.codex_dir().join("plugins").join(NAME)
}

#[test]
fn codex_install_registers_a_one_plugin_marketplace_through_codexs_own_commands() {
    let r = rig("codex-install", &["codex"]);
    let rep = r.install(Agent::Codex);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(
        rep.detail
            .contains("vitruvian-desktop-relay-mcp@vitruvian-desktop-relay-mcp"),
        "{rep:?}"
    );
    let dir = r.codex_dir();
    let market = read_json(&dir.join(".agents/plugins/marketplace.json"));
    assert_eq!(market["name"], NAME);
    assert_eq!(market["plugins"].as_array().unwrap().len(), 1);
    assert_eq!(market["plugins"][0]["name"], NAME);
    assert_eq!(
        market["plugins"][0]["source"],
        json!({"source": "local", "path": "./plugins/vitruvian-desktop-relay-mcp"})
    );
    let plugin = codex_plugin_dir(&r);
    assert_eq!(
        std::fs::read_to_string(plugin.join(".codex-plugin/plugin.json")).unwrap(),
        embedded(".codex-plugin/plugin.json")
    );
    // The agent runs this vrelay by its full path.
    assert_server(&read_json(&plugin.join(".mcp.json")), &r.cmd);
    for s in ["vrelay-setup", "vrelay-control"] {
        assert_eq!(
            std::fs::read_to_string(plugin.join(format!("skills/{s}/SKILL.md"))).unwrap(),
            embedded(&format!("skills/{s}/SKILL.md"))
        );
    }
    assert_eq!(
        r.calls(),
        [
            // First, that no marketplace of this name is someone else's, then
            // what an earlier version may have left (nothing here).
            "codex plugin marketplace list".to_string(),
            "codex plugin marketplace list".to_string(),
            format!("codex plugin marketplace add {}", dir.display()),
            "codex plugin add vitruvian-desktop-relay-mcp@vitruvian-desktop-relay-mcp".to_string(),
        ]
    );
    assert_eq!(r.json_state("cplugins.json").len(), 1);
    let home = format!("HOME={}", r.home.display());
    assert!(
        r.raw_calls().iter().all(|l| l.contains(&home)),
        "{:?}",
        r.raw_calls()
    );
}

#[test]
fn codex_install_twice_changes_nothing_and_takes_the_new_files() {
    let r = rig("codex-twice", &["codex"]);
    r.install(Agent::Codex);
    let files = tree(&r.data);
    let again = r.install(Agent::Codex);
    assert_eq!(again.outcome, Outcome::Installed, "{again:?}");
    assert_eq!(tree(&r.data), files);
    assert_eq!(r.json_state("cmarkets.json").len(), 1);
    assert_eq!(r.json_state("cplugins.json").len(), 1);
    let calls = r.calls();
    assert_eq!(
        calls
            .iter()
            .filter(|c| c.contains("marketplace add"))
            .count(),
        1,
        "{calls:?}"
    );
    assert_eq!(
        calls.iter().filter(|c| c.contains("plugin add")).count(),
        2,
        "{calls:?}"
    );
    // A moved vrelay is the one the plugin runs afterwards.
    let mut i = r.inst();
    i.command = r.root.join("elsewhere/vrelay");
    executable(&i.command, "#!/bin/sh\n");
    assert_eq!(i.install(&[Agent::Codex])[0].outcome, Outcome::Installed);
    assert_server(
        &read_json(&codex_plugin_dir(&r).join(".mcp.json")),
        &r.root.join("elsewhere/vrelay"),
    );
    assert!(r.json_state("cplugins.json")[0]["mcp"]
        .as_str()
        .unwrap()
        .contains("elsewhere/vrelay"));
}

#[test]
fn codex_install_leaves_a_marketplace_of_the_same_name_from_elsewhere_alone() {
    let r = rig("codex-foreign-market", &["codex"]);
    let dir = r.root.join("checkout");
    std::fs::create_dir_all(dir.join(".agents/plugins")).unwrap();
    std::fs::write(
        dir.join(".agents/plugins/marketplace.json"),
        json!({"name": NAME, "plugins": []}).to_string(),
    )
    .unwrap();
    put_state(&r, "cmarkets.json", json!([{"name": NAME, "path": dir}]));
    for _ in 0..2 {
        let rep = r.install(Agent::Codex);
        assert_eq!(rep.outcome, Outcome::Failed, "{rep:?}");
        assert!(
            rep.detail.contains("registered from")
                && rep.detail.contains("was left alone")
                && rep.detail.contains("codex plugin marketplace remove"),
            "{rep:?}"
        );
    }
    let markets = r.json_state("cmarkets.json");
    assert_eq!(markets.len(), 1, "{markets:?}");
    assert_eq!(markets[0]["path"], dir.to_str().unwrap());
    assert!(r.json_state("cplugins.json").is_empty());
    assert!(!r.codex_dir().exists());
    assert!(
        r.calls()
            .iter()
            .all(|c| c == "codex plugin marketplace list"),
        "{:?}",
        r.calls()
    );
}

#[test]
fn codex_uninstall_removes_the_plugin_the_marketplace_and_the_folder_and_nothing_else() {
    let r = rig("codex-uninstall", &["codex"]);
    // Somebody else's marketplace and plugin are there too.
    std::fs::create_dir_all(r.state()).unwrap();
    std::fs::write(
        r.state().join("cmarkets.json"),
        json!([{"name": "theirs", "path": "/x/theirs"}]).to_string(),
    )
    .unwrap();
    std::fs::write(
        r.state().join("cplugins.json"),
        json!([{"pluginId": "p@theirs"}]).to_string(),
    )
    .unwrap();
    r.install(Agent::Codex);
    assert_eq!(r.json_state("cmarkets.json").len(), 2);
    let rep = r.uninstall(Agent::Codex);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    let markets = r.json_state("cmarkets.json");
    assert_eq!(markets.len(), 1);
    assert_eq!(markets[0]["name"], "theirs");
    assert_eq!(r.json_state("cplugins.json")[0]["pluginId"], "p@theirs");
    assert!(!r.codex_dir().exists());
    assert!(!r.data.join("agents").exists());
    let again = r.uninstall(Agent::Codex);
    assert_eq!(
        (again.outcome, again.detail.as_str()),
        (Outcome::Skipped, "not installed")
    );
}

#[test]
fn codex_uninstall_leaves_a_marketplace_registered_from_elsewhere() {
    let r = rig("codex-uninstall-foreign", &["codex"]);
    std::fs::create_dir_all(r.state()).unwrap();
    std::fs::write(
        r.state().join("cmarkets.json"),
        json!([{"name": NAME, "path": "/x/checkout"}]).to_string(),
    )
    .unwrap();
    std::fs::create_dir_all(r.codex_dir()).unwrap();
    let rep = r.uninstall(Agent::Codex);
    assert_eq!(rep.outcome, Outcome::Skipped, "{rep:?}");
    assert!(rep.detail.contains("was left alone"), "{rep:?}");
    assert_eq!(r.json_state("cmarkets.json").len(), 1);
    assert!(
        r.calls().iter().all(|c| !c.contains("remove")),
        "{:?}",
        r.calls()
    );
}

#[test]
fn codex_not_on_path_is_skipped_and_uninstall_deletes_only_vrelays_folder() {
    let r = rig("codex-absent", &[]);
    let rep = r.install(Agent::Codex);
    assert_eq!(
        (rep.outcome, rep.detail.as_str()),
        (Outcome::Skipped, "codex is not on PATH")
    );
    assert!(!r.data.exists());
    assert_eq!(r.uninstall(Agent::Codex).outcome, Outcome::Skipped);
    std::fs::create_dir_all(r.codex_dir()).unwrap();
    let rep = r.uninstall(Agent::Codex);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    assert!(rep.detail.contains("codex is not on PATH"));
    assert!(r.calls().is_empty());
}

#[test]
fn a_codex_command_that_fails_is_a_failure_and_a_rerun_puts_it_right() {
    let r = rig("codex-fails", &["codex"]);
    r.fail_on("plugin add");
    let rep = r.install(Agent::Codex);
    assert_eq!(rep.outcome, Outcome::Failed);
    assert!(rep.detail.contains("forced failure"), "{rep:?}");
    r.stop_failing();
    assert_eq!(r.install(Agent::Codex).outcome, Outcome::Installed);
    assert_eq!(r.json_state("cplugins.json").len(), 1);
}

// --------------------------------------------------------- Claude Desktop

/// A config the way Claude Desktop writes it.
const DESKTOP_CONFIG: &str = r#"{
  "mcpServers": {
    "desktop-commander": {
      "command": "npx",
      "args": ["-y", "@wonderwhy-er/desktop-commander"]
    }
  },
  "preferences": {
    "quickEntryShortcut": "off",
    "menuBarEnabled": true
  }
}
"#;

fn desktop_rig(name: &str) -> Rig {
    let r = rig(name, &[]);
    std::fs::create_dir_all(r.desktop_dir()).unwrap();
    r
}

fn desktop_text(r: &Rig) -> String {
    std::fs::read_to_string(r.desktop_config()).unwrap()
}

fn entry_text(r: &Rig, pad: &str) -> String {
    let cmd = r.cmd.to_str().unwrap();
    format!(
        "\"vitruvian-desktop-relay-mcp\": {{\n{pad}  \"args\": [\n{pad}    \"mcp\"\n{pad}  ],\n{pad}  \"command\": \"{cmd}\"\n{pad}}}"
    )
}

#[test]
fn claude_desktop_is_skipped_when_it_has_never_been_run() {
    let r = rig("desktop-skip", &[]);
    let rep = r.install(Agent::ClaudeDesktop);
    assert_eq!(rep.outcome, Outcome::Skipped, "{rep:?}");
    assert!(rep.detail.contains("has not been run"), "{rep:?}");
    // Nothing was made, not even the folder.
    assert!(!r.home.join("Library").exists());
    assert_eq!(r.uninstall(Agent::ClaudeDesktop).outcome, Outcome::Skipped);
}

#[test]
fn claude_desktop_install_creates_the_config_when_there_is_none() {
    let r = desktop_rig("desktop-create");
    let rep = r.install(Agent::ClaudeDesktop);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(
        rep.detail
            .contains("added mcpServers.vitruvian-desktop-relay-mcp"),
        "{rep:?}"
    );
    assert_eq!(
        desktop_text(&r),
        format!(
            "{{\n  \"mcpServers\": {{\n    {}\n  }}\n}}\n",
            entry_text(&r, "    ")
        )
    );
    assert_server(&read_json(&r.desktop_config()), &r.cmd);
    // No program is run for it.
    assert!(r.calls().is_empty());
    // An empty file, and an empty object, are filled the same way.
    for start in ["", "  \n", "{}", "{\n}\n"] {
        let r = desktop_rig("desktop-empty");
        std::fs::write(r.desktop_config(), start).unwrap();
        assert_eq!(
            r.install(Agent::ClaudeDesktop).outcome,
            Outcome::Installed,
            "{start:?}"
        );
        assert_server(&read_json(&r.desktop_config()), &r.cmd);
    }
}

#[test]
fn claude_desktop_install_adds_one_entry_and_every_other_byte_stays() {
    let r = desktop_rig("desktop-add");
    std::fs::write(r.desktop_config(), DESKTOP_CONFIG).unwrap();
    assert_eq!(r.install(Agent::ClaudeDesktop).outcome, Outcome::Installed);
    let want = DESKTOP_CONFIG.replacen(
        "    }\n  },\n  \"preferences\"",
        &format!(
            "    }},\n    {}\n  }},\n  \"preferences\"",
            entry_text(&r, "    ")
        ),
        1,
    );
    assert_eq!(desktop_text(&r), want);
    let v = read_json(&r.desktop_config());
    assert_eq!(v["mcpServers"]["desktop-commander"]["command"], "npx");
    assert_eq!(v["preferences"]["menuBarEnabled"], true);
    assert_server(
        &json!({"mcpServers": {NAME: v["mcpServers"][NAME].clone()}}),
        &r.cmd,
    );
    // And taking it out gives the file back as it was.
    let rep = r.uninstall(Agent::ClaudeDesktop);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    assert_eq!(desktop_text(&r), DESKTOP_CONFIG);
}

#[test]
fn claude_desktop_install_keeps_the_files_own_indentation_and_line_endings() {
    for (name, doc) in [
        (
            "four",
            "{\n    \"mcpServers\": {\n        \"a\": {\"command\": \"x\"}\n    }\n}\n",
        ),
        (
            "tabs",
            "{\n\t\"mcpServers\": {\n\t\t\"a\": {\"command\": \"x\"}\n\t}\n}\n",
        ),
        (
            "crlf",
            "{\r\n  \"mcpServers\": {\r\n    \"a\": {\"command\": \"x\"}\r\n  }\r\n}\r\n",
        ),
        (
            "oneline",
            "{\"mcpServers\": {\"a\": {\"command\": \"x\"}}, \"b\": 1}",
        ),
        ("no-servers", "{\n  \"theme\": \"dark\"\n}\n"),
        (
            "no-newline",
            "{\n  \"mcpServers\": {\n    \"a\": {\"command\": \"x\"}\n  }\n}",
        ),
    ] {
        let r = desktop_rig(&format!("desktop-style-{name}"));
        std::fs::write(r.desktop_config(), doc).unwrap();
        let rep = r.install(Agent::ClaudeDesktop);
        assert_eq!(rep.outcome, Outcome::Installed, "{name}: {rep:?}");
        let text = desktop_text(&r);
        let ours = read_json(&r.desktop_config())["mcpServers"][NAME].clone();
        assert_server(&json!({"mcpServers": {NAME: ours}}), &r.cmd);
        // Everything that was there still is.
        let before = read_json_str(doc);
        let after = read_json_str(&text);
        for (k, v) in before.as_object().unwrap() {
            if k != "mcpServers" {
                assert_eq!(&after[k], v, "{name}");
            }
        }
        if let Some(servers) = before.get("mcpServers") {
            assert_eq!(after["mcpServers"]["a"], servers["a"], "{name}");
        }
        match name {
            "crlf" => assert!(!text.replace("\r\n", "").contains('\n'), "{name}: {text:?}"),
            "tabs" => assert!(
                text.contains("\n\t\t\"vitruvian-desktop-relay-mcp\""),
                "{name}: {text}"
            ),
            "four" => assert!(
                text.contains("\n        \"vitruvian-desktop-relay-mcp\""),
                "{name}: {text}"
            ),
            "oneline" => assert_eq!(text.lines().count(), 1, "{name}: {text}"),
            _ => {}
        }
        // And out again, to the byte (the one-line form keeps the space that
        // was before the entry, and no-servers keeps the object it made, but
        // nothing else changes).
        assert_eq!(
            r.uninstall(Agent::ClaudeDesktop).outcome,
            Outcome::Removed,
            "{name}"
        );
        let back = read_json(&r.desktop_config());
        assert_eq!(
            back.get("mcpServers").and_then(|s| s.get(NAME)),
            None,
            "{name}"
        );
        if matches!(name, "oneline") {
            assert_eq!(
                read_json_str(&desktop_text(&r)),
                read_json_str(doc),
                "{name}"
            );
        } else if !matches!(name, "no-servers") {
            assert_eq!(desktop_text(&r), doc, "{name}");
        }
    }
}

#[test]
fn claude_desktop_install_twice_changes_nothing() {
    let r = desktop_rig("desktop-twice");
    std::fs::write(r.desktop_config(), DESKTOP_CONFIG).unwrap();
    r.install(Agent::ClaudeDesktop);
    let once = desktop_text(&r);
    let again = r.install(Agent::ClaudeDesktop);
    assert_eq!(again.outcome, Outcome::Installed, "{again:?}");
    assert!(again.detail.contains("is already set"), "{again:?}");
    assert_eq!(desktop_text(&r), once);
}

#[test]
fn claude_desktop_install_follows_a_moved_vrelay_in_place() {
    let r = desktop_rig("desktop-moved");
    std::fs::write(r.desktop_config(), DESKTOP_CONFIG).unwrap();
    r.install(Agent::ClaudeDesktop);
    let before = desktop_text(&r);
    let mut i = r.inst();
    i.command = r.root.join("elsewhere/vrelay");
    executable(&i.command, "#!/bin/sh\n");
    let rep = i.install(&[Agent::ClaudeDesktop]).remove(0);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(rep.detail.contains("updated mcpServers"), "{rep:?}");
    let after = desktop_text(&r);
    assert_eq!(
        after,
        before.replace(
            r.cmd.to_str().unwrap(),
            r.root.join("elsewhere/vrelay").to_str().unwrap()
        )
    );
    let ours = read_json(&r.desktop_config())["mcpServers"][NAME].clone();
    assert_server(
        &json!({"mcpServers": {NAME: ours}}),
        &r.root.join("elsewhere/vrelay"),
    );
}

#[test]
fn claude_desktop_never_overwrites_or_removes_an_entry_it_did_not_write() {
    let cmd = "/Users/me/.local/share/vrelay/vrelay";
    for (name, entry) in [
        (
            "another program",
            json!({"command": "/usr/bin/other", "args": ["serve"]}),
        ),
        (
            "vrelay with other arguments",
            json!({"command": cmd, "args": ["run"]}),
        ),
        (
            "vrelay with an env",
            json!({"command": cmd, "args": ["mcp"], "env": {"A": "1"}}),
        ),
        (
            "a relative vrelay",
            json!({"command": "vrelay", "args": ["mcp"]}),
        ),
        ("a url", json!({"url": "https://example.com/mcp"})),
        ("not an object", json!(true)),
    ] {
        let r = desktop_rig("desktop-foreign");
        let doc = format!(
            "{{\n  \"mcpServers\": {{\n    \"vitruvian-desktop-relay-mcp\": {entry}\n  }},\n  \"x\": 1\n}}\n"
        );
        std::fs::write(r.desktop_config(), &doc).unwrap();
        let rep = r.install(Agent::ClaudeDesktop);
        assert_eq!(rep.outcome, Outcome::Failed, "{name}: {rep:?}");
        assert!(rep.detail.contains("did not write"), "{name}: {rep:?}");
        assert_eq!(desktop_text(&r), doc, "{name}");
        let rep = r.uninstall(Agent::ClaudeDesktop);
        assert_eq!(rep.outcome, Outcome::Skipped, "{name}: {rep:?}");
        assert!(rep.detail.contains("was left alone"), "{name}: {rep:?}");
        assert_eq!(desktop_text(&r), doc, "{name}");
    }
}

#[test]
fn claude_desktop_leaves_a_config_it_cannot_read_alone() {
    for doc in [
        "{\"mcpServers\": ",
        "[1, 2]",
        "not json at all",
        "{\"a\": 1} trailing",
    ] {
        let r = desktop_rig("desktop-broken");
        std::fs::write(r.desktop_config(), doc).unwrap();
        for rep in [
            r.install(Agent::ClaudeDesktop),
            r.uninstall(Agent::ClaudeDesktop),
        ] {
            assert_eq!(rep.outcome, Outcome::Failed, "{doc:?}: {rep:?}");
            assert!(rep.detail.contains("was left alone"), "{doc:?}: {rep:?}");
        }
        assert_eq!(desktop_text(&r), doc);
    }
    // mcpServers that is not an object cannot be added to.
    let r = desktop_rig("desktop-not-object");
    std::fs::write(r.desktop_config(), "{\"mcpServers\": []}").unwrap();
    let rep = r.install(Agent::ClaudeDesktop);
    assert_eq!(rep.outcome, Outcome::Failed, "{rep:?}");
    assert!(
        rep.detail
            .contains("add the \"vitruvian-desktop-relay-mcp\" entry by hand"),
        "{rep:?}"
    );
    assert_eq!(desktop_text(&r), "{\"mcpServers\": []}");
}

#[test]
fn claude_desktop_uninstall_with_nothing_to_remove_is_skipped() {
    let r = desktop_rig("desktop-uninstall-none");
    assert_eq!(r.uninstall(Agent::ClaudeDesktop).detail, "not installed");
    std::fs::write(r.desktop_config(), DESKTOP_CONFIG).unwrap();
    let rep = r.uninstall(Agent::ClaudeDesktop);
    assert_eq!(
        (rep.outcome, rep.detail.as_str()),
        (Outcome::Skipped, "not installed")
    );
    assert_eq!(desktop_text(&r), DESKTOP_CONFIG);
}

#[test]
fn claude_desktop_edits_a_linked_config_where_it_points_and_keeps_its_mode() {
    let r = desktop_rig("desktop-linked");
    let dotfiles = r.root.join("dotfiles/claude_desktop_config.json");
    std::fs::create_dir_all(dotfiles.parent().unwrap()).unwrap();
    std::fs::write(&dotfiles, DESKTOP_CONFIG).unwrap();
    std::fs::set_permissions(&dotfiles, std::fs::Permissions::from_mode(0o640)).unwrap();
    symlink(&dotfiles, r.desktop_config()).unwrap();
    r.install(Agent::ClaudeDesktop);
    assert!(std::fs::symlink_metadata(r.desktop_config())
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(std::fs::read_to_string(&dotfiles)
        .unwrap()
        .contains("vitruvian-desktop-relay-mcp"));
    assert_eq!(
        std::fs::metadata(&dotfiles).unwrap().permissions().mode() & 0o777,
        0o640
    );
    r.uninstall(Agent::ClaudeDesktop);
    assert_eq!(std::fs::read_to_string(&dotfiles).unwrap(), DESKTOP_CONFIG);
    assert!(std::fs::symlink_metadata(r.desktop_config())
        .unwrap()
        .file_type()
        .is_symlink());
}

// ---------------------------------------- the earlier name, and moving off it

const OLD: &str = LEGACY_NAME;

fn put_state(r: &Rig, file: &str, v: Value) {
    std::fs::create_dir_all(r.state()).unwrap();
    std::fs::write(r.state().join(file), v.to_string()).unwrap();
}

fn names(list: &[Value], key: &str) -> Vec<String> {
    list.iter()
        .map(|m| m[key].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_names_are_the_repositorys_convention_and_the_old_one_is_kept_for_cleaning_up() {
    assert_eq!(NAME, "vitruvian-desktop-relay-mcp");
    assert_eq!(TITLE, "Vitruvian Desktop Relay MCP");
    assert_eq!(LEGACY_NAME, "vitruvian-relay");
    assert_ne!(NAME, OLD);
}

#[test]
fn claude_install_removes_what_it_wrote_under_the_old_name_so_nothing_is_listed_twice() {
    let r = rig("migrate-claude", &["claude"]);
    std::fs::create_dir_all(r.claude_dir()).unwrap();
    put_state(
        &r,
        "markets.json",
        json!([{"name": OLD, "path": r.claude_dir()}]),
    );
    put_state(
        &r,
        "plugins.json",
        json!([{"id": format!("{OLD}@{OLD}"), "scope": "user"}]),
    );
    let rep = r.install(Agent::ClaudeCode);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(
        rep.detail.contains(&format!("removed the earlier {OLD}")),
        "{rep:?}"
    );
    assert_eq!(names(&r.json_state("markets.json"), "name"), [NAME]);
    assert_eq!(
        names(&r.json_state("plugins.json"), "id"),
        [format!("{NAME}@{NAME}")]
    );
    let calls = r.calls();
    assert!(
        calls.contains(&format!("claude plugin uninstall {OLD}@{OLD} --scope user")),
        "{calls:?}"
    );
    assert!(
        calls.contains(&format!("claude plugin marketplace remove {OLD}")),
        "{calls:?}"
    );
    // A second install finds nothing to move and says nothing about it.
    let again = r.install(Agent::ClaudeCode);
    assert!(!again.detail.contains("earlier"), "{again:?}");
}

#[test]
fn claude_install_leaves_an_old_name_marketplace_that_is_not_vrelays_alone() {
    let r = rig("migrate-claude-foreign", &["claude"]);
    let checkout = r.root.join("elsewhere");
    std::fs::create_dir_all(checkout.join(".claude-plugin")).unwrap();
    std::fs::write(
        checkout.join(".claude-plugin/marketplace.json"),
        json!({"name": OLD, "plugins": []}).to_string(),
    )
    .unwrap();
    put_state(&r, "markets.json", json!([{"name": OLD, "path": checkout}]));
    let rep = r.install(Agent::ClaudeCode);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(!rep.detail.contains("removed the earlier"), "{rep:?}");
    let markets = r.json_state("markets.json");
    assert_eq!(markets.len(), 2, "{markets:?}");
    assert!(
        r.calls()
            .iter()
            .all(|c| !c.contains(&format!("remove {OLD}"))),
        "{:?}",
        r.calls()
    );
}

#[test]
fn codex_install_removes_what_it_wrote_under_the_old_name() {
    let r = rig("migrate-codex", &["codex"]);
    std::fs::create_dir_all(r.codex_dir()).unwrap();
    put_state(
        &r,
        "cmarkets.json",
        json!([{"name": OLD, "path": r.codex_dir()}]),
    );
    put_state(
        &r,
        "cplugins.json",
        json!([{"pluginId": format!("{OLD}@{OLD}")}]),
    );
    let rep = r.install(Agent::Codex);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(
        rep.detail.contains(&format!("removed the earlier {OLD}")),
        "{rep:?}"
    );
    assert_eq!(names(&r.json_state("cmarkets.json"), "name"), [NAME]);
    assert_eq!(
        names(&r.json_state("cplugins.json"), "pluginId"),
        [format!("{NAME}@{NAME}")]
    );
    // One from elsewhere under the old name is not ours to touch.
    let r = rig("migrate-codex-foreign", &["codex"]);
    put_state(
        &r,
        "cmarkets.json",
        json!([{"name": OLD, "path": "/somewhere/else"}]),
    );
    let rep = r.install(Agent::Codex);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert_eq!(r.json_state("cmarkets.json").len(), 2);
}

#[test]
fn antigravity_install_removes_its_old_folder_and_not_somebody_elses() {
    let r = rig("migrate-agy", &["agy"]);
    let old = r.home.join(".gemini/config/plugins").join(OLD);
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("plugin.json"), json!({"name": OLD}).to_string()).unwrap();
    // As the earlier version wrote it: no marker, its server entry.
    std::fs::write(
        old.join("mcp_config.json"),
        json!({"mcpServers": {OLD: {"command": r.cmd, "args": ["mcp"]}}}).to_string(),
    )
    .unwrap();
    let rep = r.install(Agent::Antigravity);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(
        rep.detail.contains(&format!("removed the earlier {OLD}")),
        "{rep:?}"
    );
    assert!(!old.exists());
    assert!(r.antigravity_dir().join("plugin.json").is_file());
    // A folder of that name that is another plugin's stays.
    let r = rig("migrate-agy-foreign", &["agy"]);
    let old = r.home.join(".gemini/config/plugins").join(OLD);
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(
        old.join("plugin.json"),
        json!({"name": "someone-elses"}).to_string(),
    )
    .unwrap();
    let rep = r.install(Agent::Antigravity);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(
        rep.detail
            .contains(&format!("could not remove the earlier {OLD}")),
        "{rep:?}"
    );
    assert!(old.join("plugin.json").is_file());
}

#[test]
fn opencode_install_moves_its_old_entry_and_skills_and_keeps_every_comment() {
    let ours = "/Users/me/.local/share/vrelay/vrelay";
    let config = format!(
        "{{\n  // mine\n  \"mcp\": {{\n    // old vrelay\n    \"{OLD}\": {{\"type\": \"local\", \"command\": [\"{ours}\", \"mcp\"]}},\n    \"pagerduty\": {{\"type\": \"remote\", \"url\": \"https://x\"}}\n  }}\n}}\n"
    );
    let r = rig("migrate-opencode", &["opencode"]);
    std::fs::create_dir_all(r.opencode_dir().join("skills")).unwrap();
    let file = r.opencode_dir().join("opencode.jsonc");
    std::fs::write(&file, &config).unwrap();
    for s in ["vrelay-setup", "vrelay-control"] {
        let d = skills_dir(&r).join(s);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("SKILL.md"), "old").unwrap();
        std::fs::write(d.join(".vitruvian-relay"), "").unwrap();
    }
    let rep = r.install(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(
        rep.detail
            .contains(&format!("removed the earlier {OLD} MCP server")),
        "{rep:?}"
    );
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains(&format!("\"{OLD}\"")), "{text}");
    assert!(
        text.contains(&format!("\"{NAME}\""))
            && text.contains("// mine")
            && text.contains("\"pagerduty\""),
        "{text}"
    );
    assert!(
        !text.contains("// old vrelay"),
        "its own comment goes with it: {text}"
    );
    for s in ["vrelay-setup", "vrelay-control"] {
        let d = skills_dir(&r).join(s);
        assert_ne!(std::fs::read_to_string(d.join("SKILL.md")).unwrap(), "old");
        assert!(d.join(".vitruvian-desktop-relay-mcp").is_file());
        assert!(!d.join(".vitruvian-relay").exists());
    }
    // An entry of the old name that is another program's stays.
    let r = rig("migrate-opencode-foreign", &["opencode"]);
    std::fs::create_dir_all(r.opencode_dir()).unwrap();
    let theirs = format!("{{\n  \"mcp\": {{\n    \"{OLD}\": {{\"type\": \"local\", \"command\": [\"/usr/bin/other\", \"serve\"]}}\n  }}\n}}\n");
    std::fs::write(r.opencode_dir().join("opencode.jsonc"), &theirs).unwrap();
    let rep = r.install(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(!rep.detail.contains("removed the earlier"), "{rep:?}");
    assert!(
        std::fs::read_to_string(r.opencode_dir().join("opencode.jsonc"))
            .unwrap()
            .contains("/usr/bin/other")
    );
}

#[test]
fn claude_desktop_install_moves_its_old_entry_and_not_one_that_is_another_programs() {
    let r = desktop_rig("migrate-desktop");
    let old = format!(
        "{{\n  \"mcpServers\": {{\n    \"{OLD}\": {{\n      \"args\": [\n        \"mcp\"\n      ],\n      \"command\": \"/Users/me/.local/share/vrelay/vrelay\"\n    }},\n    \"keep\": {{\"command\": \"x\"}}\n  }},\n  \"prefs\": 1\n}}\n"
    );
    std::fs::write(r.desktop_config(), &old).unwrap();
    let rep = r.install(Agent::ClaudeDesktop);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(
        rep.detail.contains(&format!("removed the earlier {OLD}")),
        "{rep:?}"
    );
    let v = read_json(&r.desktop_config());
    let servers = v["mcpServers"].as_object().unwrap();
    assert_eq!(servers.keys().collect::<Vec<_>>(), ["keep", NAME]);
    assert_eq!(v["prefs"], 1);
    // The one that is another program's is left, and the new one is added.
    let r = desktop_rig("migrate-desktop-foreign");
    std::fs::write(
        r.desktop_config(),
        format!("{{\n  \"mcpServers\": {{\n    \"{OLD}\": {{\"command\": \"/usr/bin/other\", \"args\": [\"x\"]}}\n  }}\n}}\n"),
    )
    .unwrap();
    let rep = r.install(Agent::ClaudeDesktop);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    let servers = read_json(&r.desktop_config())["mcpServers"].clone();
    assert_eq!(servers[OLD]["command"], "/usr/bin/other");
    assert_eq!(servers[NAME]["args"], json!(["mcp"]));
}

#[test]
fn uninstall_clears_the_old_name_too_even_when_only_that_is_there() {
    // Claude Code: only the old registration exists.
    let r = rig("migrate-uninstall", &["claude", "codex"]);
    std::fs::create_dir_all(r.claude_dir()).unwrap();
    put_state(
        &r,
        "markets.json",
        json!([{"name": OLD, "path": r.claude_dir()}]),
    );
    put_state(
        &r,
        "plugins.json",
        json!([{"id": format!("{OLD}@{OLD}"), "scope": "user"}]),
    );
    let rep = r.uninstall(Agent::ClaudeCode);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    assert!(
        rep.detail.contains(&format!("removed the earlier {OLD}")),
        "{rep:?}"
    );
    assert!(r.json_state("markets.json").is_empty() && r.json_state("plugins.json").is_empty());
    assert!(!r.claude_dir().exists());
    // Codex: old and new both there.
    std::fs::create_dir_all(r.codex_dir()).unwrap();
    put_state(
        &r,
        "cmarkets.json",
        json!([{"name": OLD, "path": r.codex_dir()}]),
    );
    put_state(
        &r,
        "cplugins.json",
        json!([{"pluginId": format!("{OLD}@{OLD}")}]),
    );
    assert_eq!(r.install(Agent::Codex).outcome, Outcome::Installed);
    put_state(
        &r,
        "cmarkets.json",
        json!([{"name": OLD, "path": r.codex_dir()}, {"name": NAME, "path": r.codex_dir()}]),
    );
    put_state(
        &r,
        "cplugins.json",
        json!([{"pluginId": format!("{OLD}@{OLD}")}, {"pluginId": format!("{NAME}@{NAME}")}]),
    );
    let rep = r.uninstall(Agent::Codex);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    assert!(r.json_state("cmarkets.json").is_empty() && r.json_state("cplugins.json").is_empty());
    // Nothing of either: skipped, no mention of an earlier name.
    let r = rig("migrate-uninstall-none", &["claude"]);
    let rep = r.uninstall(Agent::ClaudeCode);
    assert_eq!(
        (rep.outcome, rep.detail.as_str()),
        (Outcome::Skipped, "not installed")
    );
}

#[test]
fn the_opencode_uninstall_clears_the_old_entry_too() {
    let r = rig("migrate-opencode-uninstall", &["opencode"]);
    std::fs::create_dir_all(r.opencode_dir()).unwrap();
    let file = r.opencode_dir().join("opencode.jsonc");
    let doc = format!("{{\n  \"mcp\": {{\n    \"{OLD}\": {{\"type\": \"local\", \"command\": [\"/a/vrelay\", \"mcp\"]}}\n  }}\n}}\n");
    std::fs::write(&file, &doc).unwrap();
    let rep = r.uninstall(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    assert!(
        rep.detail
            .contains(&format!("the earlier {OLD} MCP server")),
        "{rep:?}"
    );
    assert!(!std::fs::read_to_string(&file).unwrap().contains(OLD));
}

// ---- Ownership: what only vrelay wrote is what vrelay removes ---------------

const FOREIGN_OPENCODE: &str = "{\n  \"mcp\": {\n    \"vitruvian-desktop-relay-mcp\": {\n      \"type\": \"local\",\n      \"command\": [\"node\", \"/home/me/my-server.js\"]\n    }\n  }\n}\n";

fn foreign_opencode_config(r: &Rig, text: &str) -> PathBuf {
    std::fs::create_dir_all(r.opencode_dir()).unwrap();
    let config = r.opencode_dir().join("opencode.jsonc");
    std::fs::write(&config, text).unwrap();
    config
}

#[test]
fn opencode_install_does_not_overwrite_an_mcp_entry_of_the_same_name_that_is_not_vrelays() {
    for text in [
        FOREIGN_OPENCODE.to_string(),
        FOREIGN_OPENCODE
            .replace("\"mcp\": {\n    \"vitruvian-desktop-relay-mcp\"", "\"mcp\": {\n    \"servers\": {\n    \"vitruvian-desktop-relay-mcp\"")
            .replace("    }\n  }\n}", "    }\n    }\n  }\n}"),
        // vrelay's name, someone else's program: not shaped like ours.
        "{\"mcp\": {\"vitruvian-desktop-relay-mcp\": {\"command\": [\"/x/vrelay\", \"mcp\", \"--extra\"]}}}".to_string(),
        "{\"mcp\": {\"vitruvian-desktop-relay-mcp\": {\"command\": [\"/x/other\", \"mcp\"]}}}".to_string(),
    ] {
        let r = rig("opencode-foreign-entry", &["opencode"]);
        let config = foreign_opencode_config(&r, &text);
        let rep = r.install(Agent::OpenCode);
        assert_eq!(rep.outcome, Outcome::Failed, "{text}: {rep:?}");
        assert!(
            rep.detail.contains("did not write") && rep.detail.contains("left alone"),
            "{rep:?}"
        );
        assert_eq!(std::fs::read_to_string(&config).unwrap(), text);
        // Nothing else happened: no `opencode mcp add`, no skills.
        assert!(r.calls_to("opencode").is_empty(), "{:?}", r.calls());
        assert!(!skills_dir(&r).exists());
    }
}

#[test]
fn opencode_uninstall_leaves_an_mcp_entry_that_is_not_vrelays_and_says_so() {
    let r = rig("opencode-uninstall-foreign-entry", &["opencode"]);
    let config = foreign_opencode_config(&r, FOREIGN_OPENCODE);
    let rep = r.uninstall(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Skipped, "{rep:?}");
    assert!(
        rep.detail.contains("was not written by vrelay") && rep.detail.contains("left alone"),
        "{rep:?}"
    );
    assert_eq!(std::fs::read_to_string(&config).unwrap(), FOREIGN_OPENCODE);
    // With skills of ours present as well: they go, the entry stays, both said.
    let r = rig("opencode-uninstall-foreign-and-skills", &["opencode"]);
    let write = |dir: &str| {
        let d = skills_dir(&r).join(dir);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("SKILL.md"), "x").unwrap();
        std::fs::write(d.join(".vitruvian-desktop-relay-mcp"), "").unwrap();
    };
    write("vrelay-setup");
    let config = foreign_opencode_config(&r, FOREIGN_OPENCODE);
    let rep = r.uninstall(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    assert!(rep.detail.contains("skill vrelay-setup"), "{rep:?}");
    assert!(rep.detail.contains("was not written by vrelay"), "{rep:?}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), FOREIGN_OPENCODE);
    assert!(!skills_dir(&r).join("vrelay-setup").exists());
}

#[test]
fn opencode_still_removes_and_replaces_its_own_entry() {
    let r = rig("opencode-own-entry", &["opencode"]);
    assert_eq!(r.install(Agent::OpenCode).outcome, Outcome::Installed);
    // Again: its own entry is not "someone else's".
    assert_eq!(r.install(Agent::OpenCode).outcome, Outcome::Installed);
    let rep = r.uninstall(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    assert!(rep.detail.contains("MCP server in"), "{rep:?}");
}

#[test]
fn a_foreign_entry_under_the_earlier_name_survives_install_and_uninstall_in_opencode() {
    let text = "{\"mcp\": {\"vitruvian-relay\": {\"type\": \"local\", \"command\": [\"node\", \"mine.js\"]}}}";
    let r = rig("opencode-foreign-legacy", &["opencode"]);
    let config = foreign_opencode_config(&r, text);
    let rep = r.install(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    assert!(std::fs::read_to_string(&config)
        .unwrap()
        .contains("mine.js"));
    let rep = r.uninstall(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    let left = std::fs::read_to_string(&config).unwrap();
    assert!(
        left.contains("vitruvian-relay") && left.contains("mine.js"),
        "{left}"
    );
}

#[test]
fn antigravity_does_not_take_a_folder_that_only_borrows_the_name() {
    // A manifest that says this plugin's name, with nothing else of ours.
    for (label, name) in [("current", NAME), ("legacy", OLD)] {
        let r = rig(&format!("agy-borrowed-{label}"), &["agy"]);
        let dir = r.home.join(".gemini/config/plugins").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("plugin.json"), json!({"name": name}).to_string()).unwrap();
        std::fs::write(dir.join("mine.txt"), "keep").unwrap();
        // Its own server, not vrelay's.
        std::fs::write(
            dir.join("mcp_config.json"),
            json!({"mcpServers": {name: {"command": "/home/me/other-tool", "args": ["serve"]}}})
                .to_string(),
        )
        .unwrap();
        let before = tree(&dir);
        let uninstall = r.uninstall(Agent::Antigravity);
        let install = r.install(Agent::Antigravity);
        if name == NAME {
            assert_eq!(uninstall.outcome, Outcome::Failed, "{uninstall:?}");
            assert_eq!(install.outcome, Outcome::Failed, "{install:?}");
        } else {
            // The earlier name is cleaned up quietly when it is not ours.
            assert_eq!(install.outcome, Outcome::Installed, "{install:?}");
            assert!(
                install.detail.contains("could not remove the earlier"),
                "{install:?}"
            );
        }
        assert_eq!(tree(&dir), before, "{label}");
    }
}

#[test]
fn antigravity_takes_what_an_earlier_version_wrote_without_a_marker() {
    let r = rig("agy-no-marker", &["agy"]);
    let dir = r.antigravity_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("plugin.json"), embedded("plugin.json")).unwrap();
    std::fs::write(
        dir.join("mcp_config.json"),
        json!({"mcpServers": {NAME: {"command": r.cmd, "args": ["mcp"]}}}).to_string(),
    )
    .unwrap();
    assert_eq!(r.install(Agent::Antigravity).outcome, Outcome::Installed);
    assert!(dir.join(".vitruvian-desktop-relay-mcp").exists());
    assert_eq!(r.uninstall(Agent::Antigravity).outcome, Outcome::Removed);
    assert!(!dir.exists());
}

#[test]
fn a_plugin_of_the_earlier_name_with_no_marketplace_of_vrelays_is_left_in_claude_and_codex() {
    // Installed from some marketplace that is not vrelay's, whose own entry is
    // not in the list: not known to be vrelay's, so not uninstalled.
    let r = rig("legacy-claude-plugin", &["claude"]);
    put_state(
        &r,
        "plugins.json",
        json!([{"id": format!("{OLD}@{OLD}"), "scope": "user"}]),
    );
    let rep = r.install(Agent::ClaudeCode);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    let rep = r.uninstall(Agent::ClaudeCode);
    assert!(
        r.calls()
            .iter()
            .all(|c| !c.contains(&format!("uninstall {OLD}@{OLD}"))),
        "{:?} {rep:?}",
        r.calls()
    );
    assert!(names(&r.json_state("plugins.json"), "id").contains(&format!("{OLD}@{OLD}")));
    let r = rig("legacy-codex-plugin", &["codex"]);
    put_state(
        &r,
        "cplugins.json",
        json!([{"pluginId": format!("{OLD}@{OLD}")}]),
    );
    r.install(Agent::Codex);
    r.uninstall(Agent::Codex);
    assert!(
        r.calls()
            .iter()
            .all(|c| !c.contains(&format!("remove {OLD}@{OLD}"))),
        "{:?}",
        r.calls()
    );
    assert!(names(&r.json_state("cplugins.json"), "pluginId").contains(&format!("{OLD}@{OLD}")));
}

// ---- Writing a file: its mode from the start, never through a link ----------

#[test]
fn a_new_file_has_its_mode_before_anything_is_written_to_it() {
    let t = test_dir("write-mode");
    std::fs::create_dir_all(&t).unwrap();
    for mode in [0o600, 0o640, 0o644, 0o755, 0o400] {
        let p = t.join(format!("f{mode:o}"));
        let f = create_with_mode(&p, mode).unwrap();
        let meta = f.metadata().unwrap();
        assert_eq!(meta.len(), 0, "something was already in it");
        assert_eq!(meta.permissions().mode() & 0o777, mode, "{mode:o}");
    }
    // It never takes a file or a link that is already there.
    let victim = t.join("victim");
    std::fs::write(&victim, "keep").unwrap();
    symlink(&victim, t.join("planted")).unwrap();
    assert!(create_with_mode(&t.join("planted"), 0o600).is_err());
    assert!(create_with_mode(&victim, 0o600).is_err());
    assert!(create_with_mode(&t.join("dangling-target"), 0o600).is_ok());
    symlink(t.join("nowhere"), t.join("dangling")).unwrap();
    assert!(create_with_mode(&t.join("dangling"), 0o600).is_err());
    assert!(
        !t.join("nowhere").exists(),
        "it wrote through a dangling link"
    );
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
}

#[test]
fn a_file_is_written_whole_with_its_mode_and_no_temp_file_is_left() {
    let t = test_dir("write-file");
    for mode in [0o600, 0o644] {
        let p = t.join(format!("sub/cfg{mode:o}.json"));
        write_file_mode(&p, b"first", mode).unwrap();
        write_file_mode(&p, b"second", mode).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "second");
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            mode
        );
    }
    let names: Vec<_> = std::fs::read_dir(t.join("sub"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.iter().all(|n| !n.starts_with('.')), "{names:?}");
    // A 0600 file is never briefly wider: the same call over an existing file
    // with another mode ends with the new one.
    let p = t.join("sub/cfg600.json");
    write_file_mode(&p, b"x", 0o644).unwrap();
    assert_eq!(
        std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
        0o644
    );
}

#[test]
fn a_file_is_never_written_through_a_link_at_its_name() {
    let t = test_dir("write-link");
    std::fs::create_dir_all(&t).unwrap();
    let target = t.join("dotfiles/real.json");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, "mine").unwrap();
    let link = t.join("config.json");
    symlink(&target, &link).unwrap();
    let err = write_file_mode(&link, b"overwritten", 0o644).unwrap_err();
    assert!(err.contains("symbolic link"), "{err}");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "mine");
    assert!(std::fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    // Writing where the link points (what the callers that follow a link do)
    // is how a linked config is edited.
    write_file_mode(&target, b"edited", 0o644).unwrap();
    assert_eq!(std::fs::read_to_string(&link).unwrap(), "edited");
    // And no temp file was left beside either.
    assert_eq!(std::fs::read_dir(&t).unwrap().count(), 2);
    assert_eq!(
        std::fs::read_dir(target.parent().unwrap()).unwrap().count(),
        1
    );
}

#[test]
fn uninstall_leaves_a_plugin_of_the_current_name_that_has_no_marketplace_of_vrelays_behind_it() {
    // Installed by someone from a marketplace that is not registered now: not
    // known to be vrelay's, so uninstall does not remove it.
    let r = rig("uninstall-foreign-plugin-claude", &["claude"]);
    put_state(
        &r,
        "plugins.json",
        json!([{"id": format!("{NAME}@{NAME}"), "scope": "user"}]),
    );
    let rep = r.uninstall(Agent::ClaudeCode);
    assert_eq!(rep.outcome, Outcome::Skipped, "{rep:?}");
    assert!(
        r.calls().iter().all(|c| !c.contains("uninstall")),
        "{:?}",
        r.calls()
    );
    assert_eq!(r.json_state("plugins.json").len(), 1);

    let r = rig("uninstall-foreign-plugin-codex", &["codex"]);
    put_state(
        &r,
        "cplugins.json",
        json!([{"pluginId": format!("{NAME}@{NAME}")}]),
    );
    let rep = r.uninstall(Agent::Codex);
    assert_eq!(rep.outcome, Outcome::Skipped, "{rep:?}");
    assert!(
        r.calls().iter().all(|c| !c.contains("plugin remove")),
        "{:?}",
        r.calls()
    );
    assert_eq!(r.json_state("cplugins.json").len(), 1);

    // With vrelay's own marketplace registered, the plugin goes with it.
    let r = rig("uninstall-own-plugin", &["claude", "codex"]);
    assert_eq!(r.install(Agent::ClaudeCode).outcome, Outcome::Installed);
    assert_eq!(r.install(Agent::Codex).outcome, Outcome::Installed);
    assert_eq!(r.uninstall(Agent::ClaudeCode).outcome, Outcome::Removed);
    assert_eq!(r.uninstall(Agent::Codex).outcome, Outcome::Removed);
    assert!(r.json_state("plugins.json").is_empty());
    assert!(r.json_state("cplugins.json").is_empty());
}

// ---- OpenCode's config is JSONC: comments and trailing commas ---------------

const JSONC_FOREIGN: &str = r#"{
  // My own servers.
  "mcp": {
    // The one I wrote myself, under vrelay's name.
    "vitruvian-desktop-relay-mcp": {
      "type": "local", // runs my script
      "command": ["node", "/home/me/my-server.js",], /* not vrelay */
    },
  },
}
"#;

#[test]
fn a_foreign_opencode_entry_with_comments_and_a_trailing_comma_survives_install_and_uninstall() {
    let servers_form = JSONC_FOREIGN
        .replace("\"mcp\": {", "\"mcp\": {\n    \"servers\": {")
        .replace("    },\n  },\n}", "    },\n    },\n  },\n}");
    for (label, text) in [
        ("mcp", JSONC_FOREIGN.to_string()),
        ("mcp.servers", servers_form),
    ] {
        let r = rig(&format!("opencode-jsonc-{label}"), &["opencode"]);
        let config = foreign_opencode_config(&r, &text);
        let rep = r.install(Agent::OpenCode);
        assert_eq!(rep.outcome, Outcome::Failed, "{label}: {rep:?}");
        assert!(rep.detail.contains("did not write"), "{label}: {rep:?}");
        assert_eq!(std::fs::read_to_string(&config).unwrap(), text, "{label}");
        assert!(r.calls_to("opencode").is_empty(), "{:?}", r.calls());
        let rep = r.uninstall(Agent::OpenCode);
        assert_eq!(rep.outcome, Outcome::Skipped, "{label}: {rep:?}");
        assert!(
            rep.detail.contains("was not written by vrelay"),
            "{label}: {rep:?}"
        );
        assert_eq!(std::fs::read_to_string(&config).unwrap(), text, "{label}");
    }
}

#[test]
fn an_opencode_config_that_cannot_be_read_skips_opencode_only_and_says_which_file() {
    // The document does not parse at all (a key spelled with an escape, a config that never names
    // vrelay, JSON5): OpenCode is skipped, in words that name the file.
    for text in [
        "{\"mcp\": {\"vitruvian-desktop-relay-mcp\": ",
        "{\"mcp\": {\"vitruvian\\u002ddesktop-relay-mcp\": ",
        "{\"theme\": \"dark\", \"mcp\": ",
        "{theme: 'dark'}",
    ] {
        let r = rig("opencode-unreadable-entry", &["opencode"]);
        let config = foreign_opencode_config(&r, text);
        let rep = r.install(Agent::OpenCode);
        assert_eq!(rep.outcome, Outcome::Skipped, "{text}: {rep:?}");
        assert!(
            rep.detail.contains(&config.display().to_string())
                && rep.detail.contains("left OpenCode alone")
                && rep.detail.contains("Fix that file"),
            "{rep:?}"
        );
        assert!(r.calls_to("opencode").is_empty(), "{:?}", r.calls());
        assert!(!skills_dir(&r).exists());
        // Uninstall fails (a non-zero exit), naming the file.
        let rep = r.uninstall(Agent::OpenCode);
        assert_eq!(rep.outcome, Outcome::Failed, "{text}: {rep:?}");
        assert!(
            rep.detail.contains(&config.display().to_string()),
            "{rep:?}"
        );
        assert_eq!(std::fs::read_to_string(&config).unwrap(), text);
    }
}

#[test]
fn an_unreadable_opencode_config_does_not_fail_the_other_agents_or_the_command() {
    let r = rig(
        "opencode-unreadable-others",
        &["opencode", "claude", "codex", "agy"],
    );
    let config = foreign_opencode_config(&r, "{theme: 'dark'}");
    let reports = r.inst().install(&ALL);
    let by = |a: Agent| reports.iter().find(|x| x.agent == a).unwrap();
    assert_eq!(by(Agent::OpenCode).outcome, Outcome::Skipped, "{reports:?}");
    assert!(by(Agent::OpenCode)
        .detail
        .contains(&config.display().to_string()));
    for a in [Agent::ClaudeCode, Agent::Codex, Agent::Antigravity] {
        assert_ne!(by(a).outcome, Outcome::Failed, "{a:?}: {reports:?}");
    }
    assert!(
        !reports.iter().any(|x| x.outcome == Outcome::Failed),
        "{reports:?}"
    );
    assert_eq!(std::fs::read_to_string(&config).unwrap(), "{theme: 'dark'}");
}

#[test]
fn an_opencode_config_with_a_byte_order_mark_is_read_installed_into_and_uninstalled_from() {
    let ours = format!(
        "\u{feff}{{\n  // mine\n  \"theme\": \"dark\",\n  \"mcp\": {{\n    \"vitruvian-desktop-relay-mcp\": {{\"type\": \"local\", \"command\": [\"{}\", \"mcp\"]}}\n  }}\n}}\n",
        r_cmd()
    );
    let r = rig("opencode-bom-own", &["opencode"]);
    let config = foreign_opencode_config(&r, &ours);
    let rep = r.install(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    let rep = r.uninstall(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    let after = std::fs::read_to_string(&config).unwrap();
    assert!(
        after.starts_with('\u{feff}')
            && after.contains("// mine")
            && !after.contains("vitruvian-desktop-relay-mcp"),
        "{after}"
    );
    // Someone else's entry of the name, in a file with a mark: still left alone.
    let theirs = format!("\u{feff}{FOREIGN_OPENCODE}");
    let r = rig("opencode-bom-foreign", &["opencode"]);
    let config = foreign_opencode_config(&r, &theirs);
    let rep = r.install(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Failed, "{rep:?}");
    assert!(rep.detail.contains("did not write"), "{rep:?}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), theirs);
}

#[test]
fn an_uninstall_with_an_unreadable_opencode_config_exits_non_zero_and_names_the_file() {
    // The whole uninstall: Claude Code's entry is removed as usual, OpenCode's
    // config cannot be read, and what the command returns (its exit status) is
    // an error, with the file named in what it printed.
    let r = rig("opencode-unreadable-uninstall-all", &["opencode", "claude"]);
    let config = foreign_opencode_config(&r, "{theme: 'dark'}");
    let installed = r.inst().install(&[Agent::ClaudeCode]);
    assert_eq!(installed[0].outcome, Outcome::Installed, "{installed:?}");
    let reports = r.inst().uninstall(&[Agent::ClaudeCode, Agent::OpenCode]);
    assert_eq!(reports[0].outcome, Outcome::Removed, "{reports:?}");
    assert_eq!(reports[1].outcome, Outcome::Failed, "{reports:?}");
    let mut out = Vec::new();
    let result = report(&mut out, &reports, true);
    let said = String::from_utf8(out).unwrap();
    assert!(result.is_err(), "the command succeeded: {said}");
    assert!(said.contains(&config.display().to_string()), "{said}");
    // And the same for an install, which only skips OpenCode: exit zero.
    let reports = r.inst().install(&[Agent::OpenCode]);
    assert_eq!(reports[0].outcome, Outcome::Skipped);
    assert!(report(&mut Vec::new(), &reports, false).is_ok());
}

#[test]
fn a_blank_opencode_config_holds_no_entry() {
    for text in ["", "  \n\n"] {
        let r = rig("opencode-blank-config", &["opencode"]);
        foreign_opencode_config(&r, text);
        let rep = r.install(Agent::OpenCode);
        // Not refused as someone else's entry: OpenCode is asked to add it.
        // (The stand-in `opencode` cannot edit an empty file, so the report may
        // be a failure of its own; what matters is the call.)
        assert!(
            !r.calls_to("opencode").is_empty(),
            "{text:?}: refused without asking opencode: {rep:?}"
        );
    }
}

#[test]
fn an_entry_whose_value_is_not_json_but_whose_document_reads_is_present_and_not_vrelays() {
    // The document reads and the member is found; the value itself is not JSON
    // (JSON5 numbers: `NaN`, `+1`), so it cannot be
    // shown to be vrelay's: left alone, and said so, on uninstall as on install.
    let text = "{\n  \"mcp\": {\n    \"vitruvian-desktop-relay-mcp\": {\"command\": [\"node\", NaN, +1]}\n  }\n}\n";
    let r = rig("opencode-unreadable-value", &["opencode"]);
    let config = foreign_opencode_config(&r, text);
    let rep = r.install(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Failed, "{rep:?}");
    assert!(rep.detail.contains("did not write"), "{rep:?}");
    assert!(r.calls_to("opencode").is_empty(), "{:?}", r.calls());
    let rep = r.uninstall(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Skipped, "{rep:?}");
    assert!(rep.detail.contains("was not written by vrelay"), "{rep:?}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), text);
}

#[test]
fn vrelays_own_entry_is_still_recognised_when_the_person_added_comments_to_it() {
    let ours = format!(
        "{{\n  \"mcp\": {{\n    // vrelay\n    \"vitruvian-desktop-relay-mcp\": {{\n      \"type\": \"local\",\n      \"command\": [\"{}\", \"mcp\",], // mine now\n    }},\n  }},\n}}\n",
        r_cmd()
    );
    let r = rig("opencode-own-commented", &["opencode"]);
    let config = foreign_opencode_config(&r, &ours);
    // It is vrelay's shape: install goes ahead, uninstall removes it.
    let rep = r.install(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Installed, "{rep:?}");
    let rep = r.uninstall(Agent::OpenCode);
    assert_eq!(rep.outcome, Outcome::Removed, "{rep:?}");
    assert!(!std::fs::read_to_string(&config)
        .unwrap()
        .contains("vitruvian-desktop-relay-mcp"));
}

fn r_cmd() -> String {
    "/Users/x/.local/share/vrelay/vrelay".to_string()
}
