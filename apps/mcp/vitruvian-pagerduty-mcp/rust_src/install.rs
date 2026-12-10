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

//! `pdctl install` / `pdctl uninstall`: sets the PagerDuty plugin up in the AI
//! agents on this machine (Claude Code, Antigravity, OpenCode, Codex, Claude
//! Desktop, Gemini CLI) and removes it again.
//!
//! Ported from the Tesla plugin's installer
//! (`apps/mcp/vitruvian-tesla-mcp/internal/agents/{agents,jsonc}.go`).
//!
//! Every agent gets the same skills and the same MCP server, pointed at the
//! absolute path of the `pdctl` doing the install, so the agent does not depend
//! on `PATH`. Where an agent has its own installer (Claude Code's and Codex's
//! plugin commands, `opencode mcp add`, `gemini extensions link`) it is used;
//! otherwise the plugin folder or config file is written directly. A folder,
//! link, marketplace or config entry that is not this plugin's is never
//! overwritten or removed. Every file is written atomically (a temporary file
//! renamed over it) and every folder is built beside the old one and swapped
//! in whole.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// The plugin's name in every agent, and the MCP server's name in every agent
/// but Antigravity.
pub const NAME: &str = "vitruvian-pagerduty-mcp";

/// The MCP server's name in Antigravity. Antigravity names each tool
/// `mcp_<plugin>_<server>_<tool>` and drops any name longer than 64
/// characters, so the server name is kept short. `plugin/mcp_config.json`
/// uses the same name.
pub const ANTIGRAVITY_SERVER: &str = "pagerduty";

/// The binary the agents run; a Claude Desktop entry pointing at a program of
/// this name is taken to be ours.
const BINARY: &str = "pdctl";

type Res<T> = std::result::Result<T, String>;

/// One of the agents `pdctl` knows how to set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    ClaudeCode,
    Antigravity,
    OpenCode,
    Codex,
    ClaudeDesktop,
    Gemini,
}

/// Every supported agent, in the order results are reported.
pub const ALL: [Agent; 6] = [
    Agent::ClaudeCode,
    Agent::Antigravity,
    Agent::OpenCode,
    Agent::Codex,
    Agent::ClaudeDesktop,
    Agent::Gemini,
];

impl Agent {
    /// The agent's id on the command line.
    pub fn id(&self) -> &'static str {
        match self {
            Agent::ClaudeCode => "claude-code",
            Agent::Antigravity => "antigravity",
            Agent::OpenCode => "opencode",
            Agent::Codex => "codex",
            Agent::ClaudeDesktop => "claude-desktop",
            Agent::Gemini => "gemini",
        }
    }

    /// The agent's product name.
    pub fn title(&self) -> &'static str {
        match self {
            Agent::ClaudeCode => "Claude Code",
            Agent::Antigravity => "Antigravity",
            Agent::OpenCode => "OpenCode",
            Agent::Codex => "Codex",
            Agent::ClaudeDesktop => "Claude Desktop",
            Agent::Gemini => "Gemini CLI",
        }
    }
}

/// Reads a comma-separated list such as `claude-code,opencode`. Empty or
/// `all` means every agent; `gemini-cli` is another name for `gemini`.
/// Repeats are dropped.
pub fn parse_agents(list: &str) -> Res<Vec<Agent>> {
    let list = list.trim();
    if list.is_empty() || list.eq_ignore_ascii_case("all") {
        return Ok(ALL.to_vec());
    }
    let mut out = Vec::new();
    for part in list.split(',') {
        let mut id = part.trim().to_ascii_lowercase();
        if id.is_empty() {
            continue;
        }
        if id == "gemini-cli" {
            id = "gemini".into();
        }
        let agent = ALL.iter().copied().find(|a| a.id() == id).ok_or_else(|| {
            format!(
                "unknown agent {:?}: use claude-code, antigravity, opencode, codex, claude-desktop or gemini",
                part.trim()
            )
        })?;
        if !out.contains(&agent) {
            out.push(agent);
        }
    }
    if out.is_empty() {
        return Err("no agents given".into());
    }
    Ok(out)
}

/// What happened to one agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Installed,
    Removed,
    Skipped,
    Failed,
}

impl Outcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Outcome::Installed => "installed",
            Outcome::Removed => "removed",
            Outcome::Skipped => "skipped",
            Outcome::Failed => "failed",
        }
    }
}

/// The outcome for one agent, with a line of detail for the user.
#[derive(Debug, Clone)]
pub struct InstallResult {
    pub agent: Agent,
    pub outcome: Outcome,
    pub detail: String,
}

impl InstallResult {
    pub fn to_json(&self) -> Value {
        json!({
            "agent": self.agent.id(),
            "title": self.agent.title(),
            "outcome": self.outcome.as_str(),
            "detail": self.detail,
        })
    }
}

/// Runs a program with these arguments (never through a shell) and returns
/// its standard output. A failure's error carries what the program printed.
pub type Runner = Box<dyn Fn(&Path, &[String]) -> Result<String, String> + Send + Sync>;

/// Finds a program by name.
pub type LookPath = Box<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

/// Sets up or removes the plugin.
pub struct Installer {
    /// The user's home folder.
    pub home: PathBuf,
    /// `XDG_CONFIG_HOME`, if set; otherwise `home/.config`.
    pub config_home: Option<PathBuf>,
    /// pdctl's own folder (e.g. `~/.config/vitruvian/pagerduty-mcp`); the
    /// Claude Code, Codex and Gemini copies of the plugin are kept in it.
    pub data_dir: PathBuf,
    /// Overrides Claude Desktop's app data folder when set (tests).
    pub desktop_dir: Option<PathBuf>,
    /// Absolute path of the pdctl the agents run.
    pub command: PathBuf,
    /// The plugin folder: (path under `plugin/`, contents).
    pub plugin: Vec<(&'static str, &'static str)>,
    /// Runs claude, opencode, codex and gemini.
    pub run: Runner,
    /// Finds claude, agy, opencode, codex and gemini.
    pub look_path: LookPath,
}

/// Every file of `plugin/`, built into the binary.
pub fn plugin_files() -> Vec<(&'static str, &'static str)> {
    vec![
        ("plugin.json", include_str!("../plugin/plugin.json")),
        ("icon.svg", include_str!("../plugin/icon.svg")),
        ("mcp_config.json", include_str!("../plugin/mcp_config.json")),
        (".mcp.json", include_str!("../plugin/.mcp.json")),
        (
            ".claude-plugin/plugin.json",
            include_str!("../plugin/.claude-plugin/plugin.json"),
        ),
        (
            ".codex-plugin/plugin.json",
            include_str!("../plugin/.codex-plugin/plugin.json"),
        ),
        ("rules/AGENTS.md", include_str!("../plugin/rules/AGENTS.md")),
        (
            "skills/pagerduty-setup/SKILL.md",
            include_str!("../plugin/skills/pagerduty-setup/SKILL.md"),
        ),
        (
            "skills/pagerduty-triage/SKILL.md",
            include_str!("../plugin/skills/pagerduty-triage/SKILL.md"),
        ),
        (
            "skills/pagerduty-runbook-author/SKILL.md",
            include_str!("../plugin/skills/pagerduty-runbook-author/SKILL.md"),
        ),
        (
            "sidecars/panel/sidecar.json",
            include_str!("../plugin/sidecars/panel/sidecar.json"),
        ),
        (
            "sidecars/panel/package.json",
            include_str!("../plugin/sidecars/panel/package.json"),
        ),
        (
            "sidecars/panel/main.mjs",
            include_str!("../plugin/sidecars/panel/main.mjs"),
        ),
        (
            "sidecars/panel/index.html",
            include_str!("../plugin/sidecars/panel/index.html"),
        ),
        (
            "sidecars/panel/app.js",
            include_str!("../plugin/sidecars/panel/app.js"),
        ),
        (
            "sidecars/panel/styles.css",
            include_str!("../plugin/sidecars/panel/styles.css"),
        ),
        (
            "sidecars/panel/lib/pd_client.mjs",
            include_str!("../plugin/sidecars/panel/lib/pd_client.mjs"),
        ),
        (
            "sidecars/panel/lib/watcher.mjs",
            include_str!("../plugin/sidecars/panel/lib/watcher.mjs"),
        ),
        (
            "sidecars/panel/lib/decide.mjs",
            include_str!("../plugin/sidecars/panel/lib/decide.mjs"),
        ),
        (
            "sidecars/panel/lib/store.mjs",
            include_str!("../plugin/sidecars/panel/lib/store.mjs"),
        ),
    ]
}

/// Runs a real program, as `pdctl install` does.
fn exec_runner(program: &Path, args: &[String]) -> Result<String, String> {
    let name = program.file_name().map_or_else(
        || program.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let shown = format!("{name} {}", args.join(" "));
    let out = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("{shown}: could not start: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        return Ok(stdout);
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let msg = if stderr.trim().is_empty() {
        stdout.trim().to_string()
    } else {
        stderr.trim().to_string()
    };
    Err(format!("{shown}: {}: {msg}", out.status))
}

/// Finds a program on `PATH`, then in the folders agents' own installers use
/// (a GUI or launchd `PATH` is short).
fn system_look_path(
    home: &Path,
    path_env: Option<std::ffi::OsString>,
) -> impl Fn(&str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = path_env
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    dirs.retain(|d| d.is_absolute());
    if home.is_absolute() {
        for extra in [
            ".local/bin",
            "bin",
            ".claude/local",
            ".opencode/bin",
            ".bun/bin",
            ".npm-global/bin",
        ] {
            dirs.push(home.join(extra));
        }
    }
    dirs.push(PathBuf::from("/opt/homebrew/bin"));
    dirs.push(PathBuf::from("/usr/local/bin"));
    move |name: &str| {
        use std::os::unix::fs::PermissionsExt;
        dirs.iter().map(|d| d.join(name)).find(|p| {
            std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
    }
}

impl Installer {
    /// An installer for this user: `HOME`, `XDG_CONFIG_HOME`, real programs
    /// and a `PATH` lookup.
    pub fn from_env(data_dir: PathBuf, command: PathBuf) -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        let look = system_look_path(&home, std::env::var_os("PATH"));
        Installer {
            home,
            config_home,
            data_dir,
            desktop_dir: None,
            command,
            plugin: plugin_files(),
            run: Box::new(exec_runner),
            look_path: Box::new(look),
        }
    }

    /// Sets the plugin up in each agent and reports one result per agent.
    pub fn install(&self, agents: &[Agent]) -> Vec<InstallResult> {
        self.each(agents, |a| match a {
            Agent::ClaudeCode => self.install_claude(),
            Agent::Antigravity => self.install_antigravity(),
            Agent::OpenCode => self.install_opencode(),
            Agent::Codex => self.install_codex(),
            Agent::ClaudeDesktop => self.install_desktop(),
            Agent::Gemini => self.install_gemini(),
        })
    }

    /// Removes the plugin from each agent and reports one result per agent.
    pub fn uninstall(&self, agents: &[Agent]) -> Vec<InstallResult> {
        self.each(agents, |a| match a {
            Agent::ClaudeCode => self.uninstall_claude(),
            Agent::Antigravity => self.uninstall_antigravity(),
            Agent::OpenCode => self.uninstall_opencode(),
            Agent::Codex => self.uninstall_codex(),
            Agent::ClaudeDesktop => self.uninstall_desktop(),
            Agent::Gemini => self.uninstall_gemini(),
        })
    }

    fn each(
        &self,
        agents: &[Agent],
        f: impl Fn(Agent) -> Res<(Outcome, String)>,
    ) -> Vec<InstallResult> {
        agents
            .iter()
            .map(|&agent| {
                let (outcome, detail) = self
                    .validate()
                    .and_then(|()| f(agent))
                    .unwrap_or_else(|e| (Outcome::Failed, e));
                InstallResult {
                    agent,
                    outcome,
                    detail,
                }
            })
            .collect()
    }

    /// Refuses relative folders: a relative data folder would make uninstall
    /// delete a folder under whatever directory it was run from.
    fn validate(&self) -> Res<()> {
        for (what, p) in [
            ("home folder", &self.home),
            ("pdctl folder", &self.data_dir),
        ] {
            if !p.is_absolute() {
                return Err(format!(
                    "the {what} must be an absolute path, got {:?}",
                    p.display().to_string()
                ));
            }
        }
        if let Some(c) = &self.config_home {
            if !c.is_absolute() {
                return Err(format!(
                    "the config folder must be an absolute path, got {:?}",
                    c.display().to_string()
                ));
            }
        }
        Ok(())
    }

    /// The pdctl path the agents run, which must be absolute.
    fn command_str(&self) -> Res<&str> {
        if !self.command.is_absolute() {
            return Err(format!(
                "the pdctl path must be absolute, got {:?}",
                self.command.display().to_string()
            ));
        }
        path_str(&self.command)
    }

    /// The MCP server entry every agent gets, under the given name.
    fn mcp_config(&self, server: &str) -> Res<Value> {
        let cmd = self.command_str()?;
        Ok(json!({ "mcpServers": { server: { "command": cmd, "args": ["mcp"] } } }))
    }

    fn exec(&self, program: &Path, args: &[&str]) -> Res<String> {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        (self.run)(program, &args)
    }

    // ---- the plugin's files -------------------------------------------------

    fn file(&self, rel: &str) -> Res<&'static str> {
        self.plugin
            .iter()
            .find(|(p, _)| *p == rel)
            .map(|(_, c)| *c)
            .ok_or_else(|| format!("the plugin has no {rel}"))
    }

    /// Copies the plugin folder `prefix` to `dst`.
    fn copy_tree(&self, prefix: &str, dst: &Path) -> Res<()> {
        let lead = format!("{prefix}/");
        std::fs::create_dir_all(dst).map_err(|e| io_err("create", dst, e))?;
        for (p, c) in &self.plugin {
            if let Some(rest) = p.strip_prefix(&lead) {
                write_file(&dst.join(rest), c.as_bytes())?;
            }
        }
        Ok(())
    }

    fn has_tree(&self, prefix: &str) -> bool {
        let lead = format!("{prefix}/");
        self.plugin.iter().any(|(p, _)| p.starts_with(&lead))
    }

    /// The names of the plugin's skills, sorted.
    fn skill_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .plugin
            .iter()
            .filter_map(|(p, _)| {
                let rest = p.strip_prefix("skills/")?;
                let (name, _) = rest.split_once('/')?;
                Some(name.to_string())
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }

    // ---- Claude Code --------------------------------------------------------

    /// A one-plugin marketplace that Claude Code reads in place.
    fn claude_dir(&self) -> PathBuf {
        self.data_dir.join("agents").join("claude-code")
    }

    fn install_claude(&self) -> Res<(Outcome, String)> {
        let Some(claude) = (self.look_path)("claude") else {
            return Ok((Outcome::Skipped, "claude is not on PATH".into()));
        };
        self.command_str()?;
        let dir = self.claude_dir();
        let dir_s = path_str(&dir)?;
        replace_dir(&dir, |tmp| self.write_claude_marketplace(tmp))?;
        let markets = self.claude_marketplaces(&claude)?;
        let id = format!("{NAME}@{NAME}");
        let mut detail = format!("plugin {id}, read from {dir_s}");
        match markets
            .iter()
            .find(|(n, _)| n == NAME)
            .map(|(_, w)| w.clone())
        {
            Some(where_) if !same_path(Path::new(&where_), &dir) => {
                // A marketplace of the same name registered from somewhere
                // else, such as a repository checkout. Two cannot share the
                // name, so it moves here; if the move fails, the old one is
                // put back.
                self.exec(&claude, &["plugin", "marketplace", "remove", NAME])?;
                if let Err(e) = self.exec(&claude, &["plugin", "marketplace", "add", dir_s]) {
                    return Err(
                        match self.exec(&claude, &["plugin", "marketplace", "add", &where_]) {
                            Ok(_) => {
                                format!("{e} (the marketplace at {where_} is registered again)")
                            }
                            Err(r) => format!(
                                "{e}; putting back the marketplace at {where_} also failed: {r}"
                            ),
                        },
                    );
                }
                detail += &format!(" (replaced the marketplace registered from {where_})");
            }
            Some(_) => {
                // Already registered here, so this is a reinstall, usually
                // after pdctl upgraded. Claude Code keeps its own copy of the
                // catalog: re-read it so it sees the version just written.
                self.exec(&claude, &["plugin", "marketplace", "update", NAME])?;
            }
            None => {
                self.exec(&claude, &["plugin", "marketplace", "add", dir_s])?;
            }
        }
        // `plugin install` leaves an installed plugin at its cached version,
        // so an installed plugin is updated instead.
        if self.claude_plugin_installed(&claude, &id)? {
            self.exec(&claude, &["plugin", "update", &id, "--scope", "user"])?;
            detail += " (updated)";
        } else {
            self.exec(&claude, &["plugin", "install", &id, "--scope", "user"])?;
        }
        Ok((Outcome::Installed, detail))
    }

    fn uninstall_claude(&self) -> Res<(Outcome, String)> {
        let dir = self.claude_dir();
        let had_dir = dir.exists();
        let Some(claude) = (self.look_path)("claude") else {
            if !had_dir {
                return Ok((Outcome::Skipped, "claude is not on PATH".into()));
            }
            remove_dir_and_parent(&dir)?;
            return Ok((
                Outcome::Removed,
                format!(
                    "deleted {} (claude is not on PATH, so its settings were left alone)",
                    dir.display()
                ),
            ));
        };
        let mut did = had_dir;
        let markets = self.claude_marketplaces(&claude)?;
        let ours = markets
            .iter()
            .find(|(n, _)| n == NAME)
            .map(|(_, w)| w.clone());
        if let Some(where_) = &ours {
            if !same_path(Path::new(where_), &dir) {
                // Someone registered this plugin from elsewhere, such as a
                // repository checkout. That is theirs to remove.
                remove_dir_and_parent(&dir)?;
                return Ok((
                    Outcome::Skipped,
                    format!(
                        "registered from {where_}, not by pdctl install, so it was left alone \
                         (remove it with `claude plugin marketplace remove {NAME}`)"
                    ),
                ));
            }
        }
        let id = format!("{NAME}@{NAME}");
        if self.claude_plugin_installed(&claude, &id)? {
            self.exec(&claude, &["plugin", "uninstall", &id, "--scope", "user"])?;
            did = true;
        }
        if ours.is_some() {
            self.exec(&claude, &["plugin", "marketplace", "remove", NAME])?;
            did = true;
        }
        remove_dir_and_parent(&dir)?;
        if !did {
            return Ok((Outcome::Skipped, "not installed".into()));
        }
        Ok((Outcome::Removed, format!("plugin and marketplace {NAME}")))
    }

    /// Lays out a marketplace whose one plugin is `./plugin`, with an
    /// `.mcp.json` that runs this pdctl.
    fn write_claude_marketplace(&self, dir: &Path) -> Res<()> {
        let manifest = self.file(".claude-plugin/plugin.json")?;
        let m: Value = serde_json::from_str(manifest)
            .map_err(|e| format!("reading the plugin manifest: {e}"))?;
        let mut entry = json!({ "name": NAME, "source": "./plugin" });
        for k in ["description", "version", "author", "license", "keywords"] {
            if let Some(v) = m.get(k) {
                entry[k] = v.clone();
            }
        }
        let mut market = json!({ "name": NAME, "plugins": [entry] });
        if let Some(author) = m.get("author") {
            market["owner"] = author.clone();
        }
        let mcp = self.mcp_config(NAME)?;
        write_file(
            &dir.join(".claude-plugin").join("marketplace.json"),
            &marshal(&market)?,
        )?;
        write_file(
            &dir.join("plugin")
                .join(".claude-plugin")
                .join("plugin.json"),
            manifest.as_bytes(),
        )?;
        write_file(&dir.join("plugin").join(".mcp.json"), &marshal(&mcp)?)?;
        self.copy_tree("skills", &dir.join("plugin").join("skills"))
    }

    /// Each registered marketplace's name and folder.
    fn claude_marketplaces(&self, claude: &Path) -> Res<Vec<(String, String)>> {
        let out = self.exec(claude, &["plugin", "marketplace", "list", "--json"])?;
        let list: Vec<Value> = serde_json::from_str(out.trim())
            .map_err(|e| format!("reading `claude plugin marketplace list --json`: {e}"))?;
        Ok(list
            .iter()
            .filter_map(|m| {
                let name = m.get("name")?.as_str()?.to_string();
                let path = m
                    .get("path")
                    .and_then(Value::as_str)
                    .filter(|p| !p.is_empty())
                    .or_else(|| m.get("installLocation").and_then(Value::as_str))
                    .unwrap_or_default()
                    .to_string();
                Some((name, path))
            })
            .collect())
    }

    fn claude_plugin_installed(&self, claude: &Path, id: &str) -> Res<bool> {
        let out = self.exec(claude, &["plugin", "list", "--json"])?;
        let list: Vec<Value> = serde_json::from_str(out.trim())
            .map_err(|e| format!("reading `claude plugin list --json`: {e}"))?;
        Ok(list.iter().any(|p| {
            let scope = p.get("scope").and_then(Value::as_str).unwrap_or("");
            p.get("id").and_then(Value::as_str) == Some(id) && (scope.is_empty() || scope == "user")
        }))
    }

    // ---- Antigravity --------------------------------------------------------

    fn antigravity_dir(&self) -> PathBuf {
        self.home
            .join(".gemini")
            .join("config")
            .join("plugins")
            .join(NAME)
    }

    fn install_antigravity(&self) -> Res<(Outcome, String)> {
        if (self.look_path)("agy").is_none() && !is_dir(&self.home.join(".gemini")) {
            return Ok((
                Outcome::Skipped,
                "agy is not on PATH and ~/.gemini does not exist".into(),
            ));
        }
        let dir = self.antigravity_dir();
        check_antigravity_owned(&dir)?;
        let mcp = self.mcp_config(ANTIGRAVITY_SERVER)?;
        let cmd = self.command_str()?;
        replace_dir(&dir, |tmp| {
            write_file(
                &tmp.join("plugin.json"),
                self.file("plugin.json")?.as_bytes(),
            )?;
            write_file(&tmp.join("mcp_config.json"), &marshal(&mcp)?)?;
            if let Ok(icon) = self.file("icon.svg") {
                write_file(&tmp.join("icon.svg"), icon.as_bytes())?;
            }
            for tree in ["rules", "skills", "sidecars"] {
                if self.has_tree(tree) {
                    self.copy_tree(tree, &tmp.join(tree))?;
                }
            }
            rewrite_sidecar_manifest(
                &tmp.join("sidecars").join("panel").join("sidecar.json"),
                cmd,
            )
        })?;
        Ok((
            Outcome::Installed,
            format!("plugin folder {}", dir.display()),
        ))
    }

    fn uninstall_antigravity(&self) -> Res<(Outcome, String)> {
        let dir = self.antigravity_dir();
        if std::fs::symlink_metadata(&dir).is_err() {
            return Ok((Outcome::Skipped, "not installed".into()));
        }
        check_antigravity_owned(&dir)?;
        remove_all(&dir)?;
        Ok((Outcome::Removed, format!("deleted {}", dir.display())))
    }

    // ---- OpenCode -----------------------------------------------------------

    fn opencode_dir(&self) -> PathBuf {
        self.config_base().join("opencode")
    }

    fn config_base(&self) -> PathBuf {
        self.config_home
            .clone()
            .unwrap_or_else(|| self.home.join(".config"))
    }

    fn opencode_skills_dir(&self) -> PathBuf {
        self.opencode_dir().join("skills")
    }

    fn install_opencode(&self) -> Res<(Outcome, String)> {
        let Some(opencode) = (self.look_path)("opencode") else {
            return Ok((Outcome::Skipped, "opencode is not on PATH".into()));
        };
        let cmd = self.command_str()?;
        let skills = self.skill_names();
        let root = self.opencode_skills_dir();
        // Check every folder before changing anything.
        for s in &skills {
            check_skill_owned(&root.join(s))?;
        }
        // OpenCode's own command edits its config and keeps the comments in it.
        self.exec(
            &opencode,
            &["mcp", "add", "--global", NAME, "--", cmd, "mcp"],
        )?;
        for s in &skills {
            // Built whole, marker included, then swapped in: a failure part
            // way never leaves a folder a later run would not recognise.
            replace_dir(&root.join(s), |tmp| {
                self.copy_tree(&format!("skills/{s}"), tmp)?;
                write_file(&tmp.join(SKILL_MARKER), SKILL_MARKER_NOTE.as_bytes())
            })?;
        }
        // Skills an earlier version installed that this one no longer ships.
        let stale = stale_skills(&root, &skills)?;
        for s in &stale {
            remove_all(&root.join(s))?;
        }
        let mut detail = format!("MCP server {NAME} and skills {}", skills.join(", "));
        if !stale.is_empty() {
            detail += &format!("; removed old skills {}", stale.join(", "));
        }
        Ok((Outcome::Installed, detail))
    }

    fn uninstall_opencode(&self) -> Res<(Outcome, String)> {
        let skills = self.skill_names();
        let root = self.opencode_skills_dir();
        // Check every folder before changing anything, the config included.
        let mut remove = Vec::new();
        for s in &skills {
            let dst = root.join(s);
            if std::fs::symlink_metadata(&dst).is_err() {
                continue;
            }
            check_skill_owned(&dst)?;
            remove.push(s.clone());
        }
        remove.extend(stale_skills(&root, &skills)?);
        // Skills first: if one cannot be deleted, the config is still
        // untouched and a rerun finishes the job.
        let mut done = Vec::new();
        for s in &remove {
            remove_all(&root.join(s))?;
            done.push(format!("skill {s}"));
        }
        if let Some(file) = self.remove_opencode_server()? {
            done.insert(0, format!("MCP server in {}", file.display()));
        }
        if done.is_empty() {
            return Ok((Outcome::Skipped, "not installed".into()));
        }
        Ok((Outcome::Removed, done.join(", ")))
    }

    /// Deletes the server entry from OpenCode's global config, keeping the
    /// rest of the file, comments included, as it was. A config that is a
    /// link (into a dotfiles repository, say) is edited where it points.
    fn remove_opencode_server(&self) -> Res<Option<PathBuf>> {
        for name in ["opencode.jsonc", "opencode.json"] {
            let file = self.opencode_dir().join(name);
            if std::fs::symlink_metadata(&file).is_err() {
                continue;
            }
            let target = std::fs::canonicalize(&file).map_err(|e| io_err("resolve", &file, e))?;
            let mut text =
                std::fs::read_to_string(&target).map_err(|e| io_err("read", &target, e))?;
            let mut removed_any = false;
            for at in [&["mcp", "servers", NAME][..], &["mcp", NAME][..]] {
                let (out, removed) = jsonc::remove_member(&text, at).map_err(|e| {
                    format!(
                        "could not edit {} ({e}): remove the {NAME:?} entry under \"mcp\" by hand",
                        file.display()
                    )
                })?;
                if removed {
                    text = out;
                    removed_any = true;
                }
            }
            if !removed_any {
                continue;
            }
            write_file_mode(&target, text.as_bytes(), file_mode(&target))?;
            return Ok(Some(file));
        }
        Ok(None)
    }

    // ---- Codex --------------------------------------------------------------

    fn codex_dir(&self) -> PathBuf {
        self.data_dir.join("agents").join("codex")
    }

    fn install_codex(&self) -> Res<(Outcome, String)> {
        let Some(codex) = (self.look_path)("codex") else {
            return Ok((Outcome::Skipped, "codex is not on PATH".into()));
        };
        self.command_str()?;
        let dir = self.codex_dir();
        let dir_s = path_str(&dir)?;
        let markets = self.codex_marketplaces(&codex)?;
        let ours = markets
            .iter()
            .find(|(n, _)| n == NAME)
            .map(|(_, w)| w.clone());
        if let Some(where_) = &ours {
            if !same_path(Path::new(where_), &dir) {
                return Err(format!(
                    "a Codex marketplace named {NAME} is registered from {where_}, not by pdctl install, so it was \
                     left alone: remove it with `codex plugin marketplace remove {NAME}` and run this again"
                ));
            }
        }
        replace_dir(&dir, |tmp| self.write_codex_marketplace(tmp))?;
        let id = format!("{NAME}@{NAME}");
        if ours.is_none() {
            self.exec(&codex, &["plugin", "marketplace", "add", dir_s])?;
        }
        self.exec(&codex, &["plugin", "add", &id])?;
        Ok((
            Outcome::Installed,
            format!("plugin {id}, read from {dir_s}"),
        ))
    }

    fn uninstall_codex(&self) -> Res<(Outcome, String)> {
        let dir = self.codex_dir();
        let had_dir = dir.exists();
        let Some(codex) = (self.look_path)("codex") else {
            if !had_dir {
                return Ok((Outcome::Skipped, "codex is not on PATH".into()));
            }
            remove_dir_and_parent(&dir)?;
            return Ok((
                Outcome::Removed,
                format!(
                    "deleted {} (codex is not on PATH, so its settings were left alone)",
                    dir.display()
                ),
            ));
        };
        let mut did = had_dir;
        let markets = self.codex_marketplaces(&codex)?;
        let ours = markets
            .iter()
            .find(|(n, _)| n == NAME)
            .map(|(_, w)| w.clone());
        if let Some(where_) = &ours {
            if !same_path(Path::new(where_), &dir) {
                remove_dir_and_parent(&dir)?;
                return Ok((
                    Outcome::Skipped,
                    format!(
                        "registered from {where_}, not by pdctl install, so it was left alone \
                         (remove it with `codex plugin marketplace remove {NAME}`)"
                    ),
                ));
            }
            let id = format!("{NAME}@{NAME}");
            if self.codex_plugin_installed(&codex, &id)? {
                self.exec(&codex, &["plugin", "remove", &id])?;
            }
            self.exec(&codex, &["plugin", "marketplace", "remove", NAME])?;
            did = true;
        }
        remove_dir_and_parent(&dir)?;
        if !did {
            return Ok((Outcome::Skipped, "not installed".into()));
        }
        Ok((Outcome::Removed, format!("plugin and marketplace {NAME}")))
    }

    fn write_codex_marketplace(&self, dir: &Path) -> Res<()> {
        let market = json!({
            "name": NAME,
            "plugins": [{
                "name": NAME,
                "source": { "source": "local", "path": format!("./plugins/{NAME}") },
                "policy": { "installation": "AVAILABLE", "authentication": "ON_INSTALL" },
                "category": "Productivity",
            }],
        });
        let manifest = self.file(".codex-plugin/plugin.json")?;
        let mcp = self.mcp_config(NAME)?;
        write_file(
            &dir.join(".agents").join("plugins").join("marketplace.json"),
            &marshal(&market)?,
        )?;
        let plugin_dir = dir.join("plugins").join(NAME);
        write_file(
            &plugin_dir.join(".codex-plugin").join("plugin.json"),
            manifest.as_bytes(),
        )?;
        write_file(&plugin_dir.join(".mcp.json"), &marshal(&mcp)?)?;
        self.copy_tree("skills", &plugin_dir.join("skills"))
    }

    /// Reads the table `codex plugin marketplace list` prints: a
    /// `MARKETPLACE ...` header, then one marketplace per line, name first.
    fn codex_marketplaces(&self, codex: &Path) -> Res<Vec<(String, String)>> {
        let out = self.exec(codex, &["plugin", "marketplace", "list"])?;
        let mut markets = Vec::new();
        let mut started = false;
        for raw in out.lines() {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            if !started {
                if line.starts_with("No plugin marketplaces") {
                    return Ok(markets);
                }
                if !line.starts_with("MARKETPLACE") {
                    return Err(format!(
                        "reading `codex plugin marketplace list`: did not expect {line:?}"
                    ));
                }
                started = true;
                continue;
            }
            let mut fields = line.split_whitespace();
            if let (Some(name), Some(_)) = (fields.next(), fields.next()) {
                markets.push((name.to_string(), line[name.len()..].trim().to_string()));
            }
        }
        Ok(markets)
    }

    fn codex_plugin_installed(&self, codex: &Path, id: &str) -> Res<bool> {
        let out = self.exec(codex, &["plugin", "list", "--json"])?;
        let payload: Value = serde_json::from_str(out.trim())
            .map_err(|e| format!("reading `codex plugin list --json`: {e}"))?;
        Ok(payload
            .get("installed")
            .and_then(Value::as_array)
            .is_some_and(|list| {
                list.iter()
                    .any(|p| p.get("pluginId").and_then(Value::as_str) == Some(id))
            }))
    }

    // ---- Claude Desktop -----------------------------------------------------

    fn desktop_dir(&self) -> PathBuf {
        if let Some(d) = &self.desktop_dir {
            return d.clone();
        }
        if cfg!(target_os = "macos") {
            self.home
                .join("Library")
                .join("Application Support")
                .join("Claude")
        } else {
            self.config_base().join("Claude")
        }
    }

    fn desktop_config(&self) -> PathBuf {
        self.desktop_dir().join("claude_desktop_config.json")
    }

    /// The config file's real location (a link is followed) and its text, if
    /// it is there.
    fn read_desktop_config(&self) -> Res<Option<(PathBuf, String)>> {
        let file = self.desktop_config();
        if std::fs::symlink_metadata(&file).is_err() {
            return Ok(None);
        }
        let target = std::fs::canonicalize(&file).map_err(|e| io_err("resolve", &file, e))?;
        let text = std::fs::read_to_string(&target).map_err(|e| io_err("read", &target, e))?;
        Ok(Some((target, text)))
    }

    fn install_desktop(&self) -> Res<(Outcome, String)> {
        let ddir = self.desktop_dir();
        if !is_dir(&ddir) {
            return Ok((
                Outcome::Skipped,
                format!("Claude Desktop has not been run (no {})", ddir.display()),
            ));
        }
        let cmd = self.command_str()?;
        let entry = json!({ "command": cmd, "args": ["mcp"] });
        let file = self.desktop_config();
        let existing = self.read_desktop_config()?;
        let (target, text) = match &existing {
            Some((t, x)) => (t.clone(), x.clone()),
            None => (file.clone(), String::new()),
        };
        let path = ["mcpServers", NAME];
        if !text.trim().is_empty() {
            let unreadable = |e: String| {
                format!(
                    "{} is not JSON pdctl can edit ({e}), so it was left alone",
                    file.display()
                )
            };
            if jsonc::has_member(&text, &path).map_err(unreadable)? {
                let val = jsonc::member_value(&text, &path).map_err(unreadable)?;
                if !val.as_ref().is_some_and(desktop_entry_is_ours) {
                    return Err(format!(
                        "{} already has an mcpServers entry named {NAME:?} that pdctl did not write, so it was left \
                         alone: remove it (or rename it) and run this again",
                        file.display()
                    ));
                }
            }
        }
        let (next, put) = jsonc::put_member(&text, &["mcpServers"], NAME, &entry).map_err(|e| {
            format!(
                "could not edit {} ({e}): add the {NAME:?} entry by hand",
                file.display()
            )
        })?;
        if put == jsonc::Put::Unchanged {
            return Ok((
                Outcome::Installed,
                format!("mcpServers.{NAME} in {} is already set", file.display()),
            ));
        }
        let mode = if existing.is_some() {
            file_mode(&target)
        } else {
            0o644
        };
        write_file_mode(&target, next.as_bytes(), mode)?;
        let what = if put == jsonc::Put::Replaced {
            "updated"
        } else {
            "added"
        };
        Ok((
            Outcome::Installed,
            format!(
                "{what} mcpServers.{NAME} in {} (restart Claude Desktop to use it)",
                file.display()
            ),
        ))
    }

    fn uninstall_desktop(&self) -> Res<(Outcome, String)> {
        let file = self.desktop_config();
        let Some((target, text)) = self.read_desktop_config()? else {
            return Ok((Outcome::Skipped, "not installed".into()));
        };
        let path = ["mcpServers", NAME];
        let unreadable = |e: String| {
            format!(
                "{} is not JSON pdctl can edit ({e}), so it was left alone",
                file.display()
            )
        };
        if text.trim().is_empty() || !jsonc::has_member(&text, &path).map_err(unreadable)? {
            return Ok((Outcome::Skipped, "not installed".into()));
        }
        let val = jsonc::member_value(&text, &path).map_err(unreadable)?;
        if !val.as_ref().is_some_and(desktop_entry_is_ours) {
            return Ok((
                Outcome::Skipped,
                format!(
                    "the mcpServers entry named {NAME:?} in {} was not written by pdctl, so it was left alone",
                    file.display()
                ),
            ));
        }
        let (next, _) = jsonc::remove_member(&text, &path).map_err(|e| {
            format!(
                "could not edit {} ({e}): remove the {NAME:?} entry under \"mcpServers\" by hand",
                file.display()
            )
        })?;
        write_file_mode(&target, next.as_bytes(), file_mode(&target))?;
        Ok((
            Outcome::Removed,
            format!("mcpServers.{NAME} in {}", file.display()),
        ))
    }

    // ---- Gemini CLI ---------------------------------------------------------

    /// The extension folder pdctl writes and Gemini CLI links to.
    fn gemini_source(&self) -> PathBuf {
        self.data_dir.join("agents").join("gemini")
    }

    /// Where Gemini CLI keeps the installed (linked) extension.
    fn gemini_installed(&self) -> PathBuf {
        self.home.join(".gemini").join("extensions").join(NAME)
    }

    fn install_gemini(&self) -> Res<(Outcome, String)> {
        let Some(gemini) = (self.look_path)("gemini") else {
            return Ok((Outcome::Skipped, "gemini is not on PATH".into()));
        };
        self.command_str()?;
        let source = self.gemini_source();
        let source_s = path_str(&source)?;
        let installed = self.gemini_installed();
        let linked_to_us = check_gemini_owned(&installed, &source)?;
        replace_dir(&source, |tmp| self.write_gemini_extension(tmp))?;
        if !linked_to_us {
            if std::fs::symlink_metadata(&installed).is_ok() {
                self.exec(&gemini, &["extensions", "uninstall", NAME])?;
            }
            self.exec(&gemini, &["extensions", "link", "--consent", source_s])?;
        }
        Ok((
            Outcome::Installed,
            format!("extension {NAME}, linked from {source_s}"),
        ))
    }

    fn uninstall_gemini(&self) -> Res<(Outcome, String)> {
        let source = self.gemini_source();
        let installed = self.gemini_installed();
        let had_source = std::fs::symlink_metadata(&source).is_ok();
        let has_installed = std::fs::symlink_metadata(&installed).is_ok();
        let gemini = (self.look_path)("gemini");
        let mut done = Vec::new();
        if has_installed {
            check_gemini_owned(&installed, &source)?;
            match &gemini {
                Some(g) => {
                    self.exec(g, &["extensions", "uninstall", NAME])?;
                    done.push(format!("extension {NAME}"));
                }
                None => {
                    remove_all(&installed)?;
                    done.push(format!(
                        "deleted {} (gemini is not on PATH, so its settings were left alone)",
                        installed.display()
                    ));
                }
            }
        }
        if had_source {
            remove_dir_and_parent(&source)?;
            done.push(format!("deleted {}", source.display()));
        }
        if done.is_empty() {
            let why = if gemini.is_none() {
                "gemini is not on PATH"
            } else {
                "not installed"
            };
            return Ok((Outcome::Skipped, why.into()));
        }
        Ok((Outcome::Removed, done.join(", ")))
    }

    fn write_gemini_extension(&self, dir: &Path) -> Res<()> {
        let manifest: Value = serde_json::from_str(self.file("plugin.json")?)
            .map_err(|e| format!("reading the plugin manifest: {e}"))?;
        let version = manifest
            .get("version")
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .unwrap_or("0.1.0");
        let description = manifest
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("");
        let cmd = self.command_str()?;
        let ext = json!({
            "name": NAME,
            "version": version,
            "description": description,
            "contextFileName": "GEMINI.md",
            "mcpServers": { NAME: { "command": cmd, "args": ["mcp"] } },
        });
        write_file(&dir.join("gemini-extension.json"), &marshal(&ext)?)?;
        write_file(&dir.join(SKILL_MARKER), SKILL_MARKER_NOTE.as_bytes())?;
        self.copy_tree("skills", &dir.join("skills"))?;
        write_file(
            &dir.join("GEMINI.md"),
            self.file("rules/AGENTS.md")?.as_bytes(),
        )
    }
}

/// Points the Antigravity sidecar at this pdctl. A plugin without a sidecar
/// is left as it is.
fn rewrite_sidecar_manifest(path: &Path, command: &str) -> Res<()> {
    let data = match std::fs::read_to_string(path) {
        Ok(d) => d,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(io_err("read", path, e)),
    };
    let mut m: Value =
        serde_json::from_str(&data).map_err(|e| format!("reading sidecar.json: {e}"))?;
    let obj = m
        .as_object_mut()
        .ok_or("sidecar.json is not a JSON object")?;
    obj.insert("args".into(), json!(["main.mjs", "--pdctl", command]));
    write_file(path, &marshal(&m)?)
}

/// Refuses a plugin folder that some other plugin owns, and a link: install
/// never writes one, so it is someone's own setup, such as a link into a
/// checkout.
fn check_antigravity_owned(dir: &Path) -> Res<()> {
    let meta = match std::fs::symlink_metadata(dir) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(io_err("read", dir, e)),
    };
    if meta.file_type().is_symlink() {
        return Err(format!(
            "{} is a link, not a folder pdctl wrote, so it was left alone: remove the link and run this again",
            dir.display()
        ));
    }
    let ours = std::fs::read_to_string(dir.join("plugin.json"))
        .ok()
        .and_then(|d| serde_json::from_str::<Value>(&d).ok())
        .is_some_and(|m| m.get("name").and_then(Value::as_str) == Some(NAME));
    if ours {
        return Ok(());
    }
    Err(format!(
        "{} exists but is not this plugin, so it was left alone: move it away and run this again",
        dir.display()
    ))
}

/// Whether a Claude Desktop entry is one pdctl wrote: exactly
/// `{"command": "/abs/path/pdctl", "args": ["mcp"]}`.
fn desktop_entry_is_ours(v: &Value) -> bool {
    let Some(o) = v.as_object() else {
        return false;
    };
    if o.len() != 2 || o.get("args") != Some(&json!(["mcp"])) {
        return false;
    }
    o.get("command").and_then(Value::as_str).is_some_and(|c| {
        let p = Path::new(c);
        p.is_absolute() && p.file_name().is_some_and(|n| n == BINARY)
    })
}

/// The file `gemini extensions link` (and `install`) writes into the
/// extension folder it creates, recording where the extension came from:
/// `{"type": "link", "source": "<folder>"}` for a link.
const GEMINI_INSTALL_METADATA: &str = ".gemini-extension-install.json";

/// Whether the Gemini CLI extension folder is ours: a link to our source
/// folder (reported as `true`), or a folder carrying our marker. A link is
/// either a symlink or the folder `gemini extensions link` makes, which holds
/// nothing but [`GEMINI_INSTALL_METADATA`] naming our source. Anything else
/// (other files, another source, another install type) is refused.
fn check_gemini_owned(installed: &Path, source: &Path) -> Res<bool> {
    let meta = match std::fs::symlink_metadata(installed) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(io_err("read", installed, e)),
    };
    if meta.file_type().is_symlink() {
        let mut target = std::fs::read_link(installed).unwrap_or_default();
        if !target.is_absolute() {
            target = installed.parent().unwrap_or(Path::new("/")).join(target);
        }
        if same_path(&target, source) {
            return Ok(true);
        }
        return Err(format!(
            "{} is a link to {}, not pdctl's {}, so it was left alone",
            installed.display(),
            target.display(),
            source.display()
        ));
    }
    if installed.join(SKILL_MARKER).exists() {
        return Ok(false);
    }
    if gemini_link_folder_is_ours(installed, source)? {
        return Ok(true);
    }
    Err(format!(
        "{} exists but was not installed by pdctl, so it was left alone: move it away and run this again",
        installed.display()
    ))
}

/// Whether `installed` is the folder `gemini extensions link` made for our
/// source: a real folder holding only [`GEMINI_INSTALL_METADATA`], whose
/// `type` is `link` and whose `source` is `source`. Any other file in it, or
/// metadata that does not parse or names something else, makes it not ours.
fn gemini_link_folder_is_ours(installed: &Path, source: &Path) -> Res<bool> {
    if !std::fs::symlink_metadata(installed).is_ok_and(|m| m.is_dir()) {
        return Ok(false);
    }
    let entries = std::fs::read_dir(installed).map_err(|e| io_err("read", installed, e))?;
    for entry in entries {
        let entry = entry.map_err(|e| io_err("read", installed, e))?;
        if entry.file_name() != GEMINI_INSTALL_METADATA {
            return Ok(false);
        }
    }
    let meta_path = installed.join(GEMINI_INSTALL_METADATA);
    if !std::fs::symlink_metadata(&meta_path).is_ok_and(|m| m.is_file()) {
        return Ok(false);
    }
    let Ok(text) = std::fs::read_to_string(&meta_path) else {
        return Ok(false);
    };
    let Ok(meta) = serde_json::from_str::<Value>(&text) else {
        return Ok(false);
    };
    if meta.get("type").and_then(Value::as_str) != Some("link") {
        return Ok(false);
    }
    let Some(linked) = meta.get("source").and_then(Value::as_str) else {
        return Ok(false);
    };
    let linked = Path::new(linked);
    Ok(linked.is_absolute() && same_path(linked, source))
}

/// Left in each folder install writes outside its own data folder, so a later
/// install or uninstall knows the folder is this plugin's.
const SKILL_MARKER: &str = ".vitruvian-pagerduty-mcp";

const SKILL_MARKER_NOTE: &str =
    "Written by `pdctl install`; `pdctl uninstall` removes this folder.\n";

/// Refuses a skill folder that is not this plugin's: one with no marker,
/// unless it is a link to the same skill inside a copy of this plugin (an
/// older hand install).
fn check_skill_owned(dir: &Path) -> Res<()> {
    let meta = match std::fs::symlink_metadata(dir) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(io_err("read", dir, e)),
    };
    let skill = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if meta.file_type().is_symlink() {
        if std::fs::read_link(dir).is_ok_and(|t| links_to_our_skill(&t, &skill)) {
            return Ok(());
        }
    } else if dir.join(SKILL_MARKER).exists() {
        return Ok(());
    }
    Err(format!(
        "{} exists but is not this plugin's skill, so it was left alone: move it away and run this again",
        dir.display()
    ))
}

/// `.../vitruvian-pagerduty-mcp/skills/<skill>` (an installed plugin folder)
/// or `.../vitruvian-pagerduty-mcp/plugin/skills/<skill>` (a checkout).
fn links_to_our_skill(target: &Path, skill: &str) -> bool {
    let parts: Vec<String> = target
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    let n = parts.len();
    if n < 3 || parts[n - 1] != skill || parts[n - 2] != "skills" {
        return false;
    }
    parts[n - 3] == NAME || (n >= 4 && parts[n - 3] == "plugin" && parts[n - 4] == NAME)
}

/// Skill folders carrying this plugin's marker whose names are not in
/// `current`: skills an earlier version shipped.
fn stale_skills(root: &Path, current: &[String]) -> Res<Vec<String>> {
    let entries = match std::fs::read_dir(root) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_err("read", root, e)),
    };
    let mut stale = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| io_err("read", root, e))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        // file_type does not follow links, so a link is never a stale skill.
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if current.contains(&name) || !is_dir {
            continue;
        }
        if entry.path().join(SKILL_MARKER).exists() {
            stale.push(name);
        }
    }
    stale.sort();
    Ok(stale)
}

// ---- files ------------------------------------------------------------------

fn path_str(p: &Path) -> Res<&str> {
    p.to_str()
        .ok_or_else(|| format!("{} is not UTF-8", p.display()))
}

fn io_err(what: &str, p: &Path, e: std::io::Error) -> String {
    format!("{what} {}: {e}", p.display())
}

/// Removes a file, link or folder (a link itself, never what it points at).
fn remove_all(p: &Path) -> Res<()> {
    let Ok(m) = std::fs::symlink_metadata(p) else {
        return Ok(());
    };
    let r = if m.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    };
    r.map_err(|e| io_err("remove", p, e))
}

/// Removes `dir`, then its parent (the `agents` folder) if nothing else is in
/// it.
fn remove_dir_and_parent(dir: &Path) -> Res<()> {
    remove_all(dir)?;
    if let Some(parent) = dir.parent() {
        let _ = std::fs::remove_dir(parent);
    }
    Ok(())
}

fn unique_suffix() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!(
        "{}-{}-{nanos}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Builds the new folder beside the old one and swaps it in, so an agent
/// never reads a half-written plugin.
fn replace_dir(dir: &Path, build: impl FnOnce(&Path) -> Res<()>) -> Res<()> {
    use std::os::unix::fs::PermissionsExt;
    let parent = dir.parent().ok_or("a folder with no parent")?;
    std::fs::create_dir_all(parent).map_err(|e| io_err("create", parent, e))?;
    let base = dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut attempt = 0;
    let tmp = loop {
        let candidate = parent.join(format!(".{base}-{}", unique_suffix()));
        match std::fs::create_dir(&candidate) {
            Ok(()) => break candidate,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempt < 100 => {
                attempt += 1
            }
            Err(e) => return Err(io_err("create", &candidate, e)),
        }
    };
    let _cleanup = Cleanup(tmp.clone());
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| io_err("chmod", &tmp, e))?;
    build(&tmp)?;
    remove_all(dir)?;
    std::fs::rename(&tmp, dir).map_err(|e| io_err("rename to", dir, e))
}

fn write_file(name: &Path, data: &[u8]) -> Res<()> {
    write_file_mode(name, data, 0o644)
}

fn file_mode(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p)
        .map(|m| m.permissions().mode() & 0o777)
        .unwrap_or(0o644)
}

/// Writes `data` to `name` with `mode`, atomically: into a new temporary file
/// in the same folder, then renamed over `name`, so a crash never leaves a
/// truncated file. A link at `name` is refused, not followed: a caller that
/// means to edit where a link points resolves it first and passes the target.
fn write_file_mode(name: &Path, data: &[u8], mode: u32) -> Res<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let parent = name.parent().ok_or("a file with no folder")?;
    std::fs::create_dir_all(parent).map_err(|e| io_err("create", parent, e))?;
    if std::fs::symlink_metadata(name).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!(
            "{} is a symbolic link; pdctl does not write through one",
            name.display()
        ));
    }
    let base = name
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut attempt = 0;
    let (tmp, mut f) = loop {
        let tmp = parent.join(format!(".{base}-{}", unique_suffix()));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&tmp)
        {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempt < 100 => {
                attempt += 1
            }
            Err(e) => return Err(io_err("write", name, e)),
        }
    };
    let mut write = || -> std::io::Result<()> {
        f.set_permissions(std::fs::Permissions::from_mode(mode))?;
        f.write_all(data)?;
        f.sync_all()?;
        std::fs::rename(&tmp, name)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        io_err("write", name, e)
    })
}

fn marshal(v: &Value) -> Res<Vec<u8>> {
    let mut data = serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?;
    data.push(b'\n');
    Ok(data)
}

fn is_dir(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_dir())
}

fn same_path(a: &Path, b: &Path) -> bool {
    let clean = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    clean(a) == clean(b)
}

/// Editing one member of a JSON-with-comments document (Claude Desktop's and
/// OpenCode's configs) and leaving every other byte alone, so the person's
/// comments and layout survive. Ported from
/// `apps/suites/vitruvian-relay/connector/src/jsonc.rs` (itself from the Tesla
/// plugin's `jsonc.go`).
///
/// All positions are byte offsets, and every one of them is at an ASCII
/// character (a quote, brace, comma, slash or newline) or at the end of the
/// text, so slicing the document there is always on a character boundary.
mod jsonc {
    use serde_json::Value;

    /// Deletes one object member and reports whether it was there. Comment
    /// lines directly above the member go with it, and so does a `//`
    /// comment on its own last line.
    pub fn remove_member(doc: &str, path: &[&str]) -> Result<(String, bool), String> {
        let Some((last, parents)) = path.split_last() else {
            return Err("empty path".into());
        };
        let root = parse(doc)?;
        let mut obj = &root;
        for key in parents {
            match obj.index(key).and_then(|i| obj.members[i].obj.as_ref()) {
                Some(o) => obj = o,
                None => return Ok((doc.to_string(), false)),
            }
        }
        let Some(idx) = obj.index(last) else {
            return Ok((doc.to_string(), false));
        };
        let m = &obj.members[idx];
        // Nothing before this belongs to the member.
        let mut bound = obj.open + 1;
        if idx > 0 {
            let prev = &obj.members[idx - 1];
            bound = prev.value_end;
            if let Some(c) = prev.comma {
                bound = c + 1;
            }
        }
        let (start, line_start) = leading_start(doc, m.key_start, bound);

        let out = match m.comma {
            // "key": value,  -> drop through the comma and the rest of its line.
            Some(comma) => format!("{}{}", &doc[..start], &doc[trailing_end(doc, comma + 1)..]),
            None if idx > 0 => {
                // Last member: drop the comma before it, then the member
                // itself and any comment after it, keeping the line break
                // that closes the object.
                let prev_comma = obj.members[idx - 1]
                    .comma
                    .ok_or("a member has no comma before the next one")?;
                let mut from = start;
                if line_start && from > prev_comma + 1 {
                    from -= 1; // the newline before the member's first line
                    if from > prev_comma + 1 && doc.as_bytes()[from - 1] == b'\r' {
                        from -= 1;
                    }
                }
                format!(
                    "{}{}{}",
                    &doc[..prev_comma],
                    &doc[prev_comma + 1..from],
                    &doc[line_rest_end(doc, m.value_end)..]
                )
            }
            // The only member: its comment lines and the rest of its line go
            // with it; comments elsewhere in the object stay.
            None => format!(
                "{}{}",
                &doc[..start],
                &doc[trailing_end(doc, m.value_end)..]
            ),
        };

        // Never hand back something that no longer reads, or still has the member.
        let check = parse(&out).map_err(|e| format!("the edit would break the file: {e}"))?;
        if check.lookup(path) {
            return Err("the entry is listed more than once".into());
        }
        Ok((out, true))
    }

    fn leading_start(doc: &str, key_start: usize, bound: usize) -> (usize, bool) {
        let mut ls = doc[..key_start].rfind('\n').map_or(0, |i| i + 1);
        if ls < bound || !doc[ls..key_start].trim().is_empty() {
            return (key_start, false);
        }
        while ls > bound {
            let prev = doc[..ls - 1].rfind('\n').map_or(0, |i| i + 1);
            if prev < bound || !doc[prev..ls - 1].trim().starts_with("//") {
                break;
            }
            ls = prev;
        }
        (ls, true)
    }

    fn line_rest_end(doc: &str, i: usize) -> usize {
        let b = doc.as_bytes();
        let mut j = i;
        while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
            j += 1;
        }
        if doc[j..].starts_with("//") {
            while j < b.len() && b[j] != b'\n' && b[j] != b'\r' {
                j += 1;
            }
        }
        j
    }

    fn trailing_end(doc: &str, i: usize) -> usize {
        let b = doc.as_bytes();
        let mut j = i;
        while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
            j += 1;
        }
        if doc[j..].starts_with("//") {
            j = match doc[j..].find('\n') {
                Some(nl) => j + nl,
                None => b.len(),
            };
        }
        if j == b.len() {
            j
        } else if b[j] == b'\n' {
            j + 1
        } else if doc[j..].starts_with("\r\n") {
            j + 2
        } else {
            j
        }
    }

    struct Object {
        open: usize,
        close: usize,
        members: Vec<Member>,
    }

    struct Member {
        key: String,
        key_start: usize,
        value_start: usize,
        value_end: usize,
        comma: Option<usize>,
        obj: Option<Object>,
    }

    impl Object {
        fn index(&self, key: &str) -> Option<usize> {
            self.members.iter().position(|m| m.key == key)
        }

        fn lookup(&self, path: &[&str]) -> bool {
            let Some((first, rest)) = path.split_first() else {
                return false;
            };
            match self.index(first) {
                None => false,
                Some(_) if rest.is_empty() => true,
                Some(i) => self.members[i].obj.as_ref().is_some_and(|o| o.lookup(rest)),
            }
        }
    }

    fn parse(doc: &str) -> Result<Object, String> {
        let start = if doc.starts_with('\u{feff}') { 3 } else { 0 };
        let mut p = Parser { s: doc, i: start };
        p.space()?;
        if p.at() != Some(b'{') {
            return Err("the file is not a JSON object".into());
        }
        let obj = p.object()?;
        p.space()?;
        if p.i != doc.len() {
            return Err(format!("unexpected text at byte {}", p.i));
        }
        Ok(obj)
    }

    struct Parser<'a> {
        s: &'a str,
        i: usize,
    }

    impl Parser<'_> {
        fn at(&self) -> Option<u8> {
            self.s.as_bytes().get(self.i).copied()
        }

        fn space(&mut self) -> Result<(), String> {
            while let Some(c) = self.at() {
                let rest = &self.s[self.i..];
                if matches!(c, b' ' | b'\t' | b'\n' | b'\r') {
                    self.i += 1;
                } else if rest.starts_with("//") {
                    self.i = match rest.find('\n') {
                        Some(nl) => self.i + nl + 1,
                        None => self.s.len(),
                    };
                } else if let Some(after) = rest.strip_prefix("/*") {
                    match after.find("*/") {
                        Some(end) => self.i += end + 4,
                        None => return Err("unterminated comment".into()),
                    }
                } else {
                    break;
                }
            }
            Ok(())
        }

        fn value(&mut self) -> Result<Option<Object>, String> {
            self.space()?;
            match self.at() {
                None => Err("unexpected end of file".into()),
                Some(b'{') => self.object().map(Some),
                Some(b'[') => self.array().map(|()| None),
                Some(b'"') => self.string().map(|_| None),
                Some(c) => {
                    let start = self.i;
                    while let Some(d) = self.at() {
                        if b",]}/ \t\r\n".contains(&d) {
                            break;
                        }
                        self.i += 1;
                    }
                    if self.i == start {
                        return Err(format!("unexpected {:?} at byte {}", c as char, self.i));
                    }
                    Ok(None)
                }
            }
        }

        fn string(&mut self) -> Result<String, String> {
            let start = self.i;
            self.i += 1;
            while let Some(c) = self.at() {
                match c {
                    b'\\' => self.i += 2,
                    b'"' => {
                        self.i += 1;
                        return serde_json::from_str(&self.s[start..self.i])
                            .map_err(|e| format!("bad string at byte {start}: {e}"));
                    }
                    _ => self.i += 1,
                }
            }
            Err("unterminated string".into())
        }

        fn expect(&mut self, c: u8) -> Result<(), String> {
            self.space()?;
            if self.at() != Some(c) {
                return Err(format!("expected {:?} at byte {}", c as char, self.i));
            }
            self.i += 1;
            Ok(())
        }

        fn object(&mut self) -> Result<Object, String> {
            let mut o = Object {
                open: self.i,
                close: 0,
                members: Vec::new(),
            };
            self.i += 1;
            loop {
                self.space()?;
                if self.at() == Some(b'}') {
                    o.close = self.i;
                    self.i += 1;
                    return Ok(o);
                }
                if self.at() != Some(b'"') {
                    return Err(format!("expected a key at byte {}", self.i));
                }
                let key_start = self.i;
                let key = self.string()?;
                self.expect(b':')?;
                self.space()?;
                let value_start = self.i;
                let obj = self.value()?;
                let value_end = self.i;
                self.space()?;
                let comma = if self.at() == Some(b',') {
                    let c = self.i;
                    self.i += 1;
                    Some(c)
                } else {
                    None
                };
                o.members.push(Member {
                    key,
                    key_start,
                    value_start,
                    value_end,
                    comma,
                    obj,
                });
                if comma.is_none() {
                    self.expect(b'}')?;
                    o.close = self.i - 1;
                    return Ok(o);
                }
            }
        }

        fn array(&mut self) -> Result<(), String> {
            self.i += 1;
            loop {
                self.space()?;
                if self.at() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                self.value()?;
                self.space()?;
                if self.at() == Some(b',') {
                    self.i += 1;
                    continue;
                }
                return self.expect(b']');
            }
        }
    }

    /// What [`put_member`] did.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Put {
        Added,
        Replaced,
        Unchanged,
    }

    /// Whether the object member at `path` is there.
    pub fn has_member(doc: &str, path: &[&str]) -> Result<bool, String> {
        Ok(parse(doc)?.lookup(path))
    }

    /// The member's value as written, if it is there and reads as JSON once
    /// comments and trailing commas are taken out.
    pub fn member_value(doc: &str, path: &[&str]) -> Result<Option<Value>, String> {
        let root = parse(doc)?;
        let Some((last, parents)) = path.split_last() else {
            return Err("empty path".into());
        };
        let mut obj = &root;
        for key in parents {
            match obj.index(key).and_then(|i| obj.members[i].obj.as_ref()) {
                Some(o) => obj = o,
                None => return Ok(None),
            }
        }
        let Some(i) = obj.index(last) else {
            return Ok(None);
        };
        let m = &obj.members[i];
        Ok(serde_json::from_str(&strip_jsonc(&doc[m.value_start..m.value_end])).ok())
    }

    /// `text` with its comments and the commas before a `}` or `]` taken out.
    pub fn strip_jsonc(text: &str) -> String {
        #[derive(Clone, Copy, PartialEq)]
        enum In {
            Code,
            Str,
            Line,
            Block,
        }
        let chars: Vec<char> = text.chars().collect();
        let mut no_comments = String::with_capacity(text.len());
        let (mut state, mut i) = (In::Code, 0);
        while i < chars.len() {
            let c = chars[i];
            let next = chars.get(i + 1).copied();
            match state {
                In::Code => match (c, next) {
                    ('"', _) => {
                        state = In::Str;
                        no_comments.push(c);
                    }
                    ('/', Some('/')) => {
                        state = In::Line;
                        i += 1;
                    }
                    ('/', Some('*')) => {
                        state = In::Block;
                        no_comments.push(' ');
                        i += 1;
                    }
                    _ => no_comments.push(c),
                },
                In::Str => {
                    no_comments.push(c);
                    if c == '\\' {
                        if let Some(n) = next {
                            no_comments.push(n);
                            i += 1;
                        }
                    } else if c == '"' {
                        state = In::Code;
                    }
                }
                In::Line => {
                    if c == '\n' {
                        state = In::Code;
                        no_comments.push(c);
                    }
                }
                In::Block => {
                    if c == '*' && next == Some('/') {
                        state = In::Code;
                        i += 1;
                    }
                }
            }
            i += 1;
        }
        let chars: Vec<char> = no_comments.chars().collect();
        let mut out = String::with_capacity(chars.len());
        let (mut in_string, mut i) = (false, 0);
        while i < chars.len() {
            let c = chars[i];
            if in_string {
                out.push(c);
                if c == '\\' {
                    if let Some(n) = chars.get(i + 1) {
                        out.push(*n);
                        i += 1;
                    }
                } else if c == '"' {
                    in_string = false;
                }
            } else if c == '"' {
                in_string = true;
                out.push(c);
            } else if c == ',' {
                let rest = chars[i + 1..].iter().find(|x| !x.is_whitespace());
                if !matches!(rest, Some('}') | Some(']')) {
                    out.push(c);
                }
            } else {
                out.push(c);
            }
            i += 1;
        }
        out
    }

    /// Sets the member `key` of the object at `parents` (made, with any
    /// objects on the way, if they are not there) to `value`, leaving every
    /// other byte alone. An empty document becomes an object holding just
    /// this.
    pub fn put_member(
        doc: &str,
        parents: &[&str],
        key: &str,
        value: &Value,
    ) -> Result<(String, Put), String> {
        if doc.trim().is_empty() {
            let mut inner = serde_json::json!({ key: value });
            for p in parents.iter().rev() {
                inner = serde_json::json!({ *p: inner });
            }
            return Ok((format!("{}\n", pretty(&inner, "  ", 0, "\n")?), Put::Added));
        }
        let root = parse(doc)?;
        let mut obj = &root;
        let mut depth = 0;
        let mut missing: &[&str] = &[];
        for (i, p) in parents.iter().enumerate() {
            match obj.index(p) {
                Some(j) => match &obj.members[j].obj {
                    Some(o) => {
                        obj = o;
                        depth += 1;
                    }
                    None => return Err(format!("{p:?} is not an object")),
                },
                None => {
                    missing = &parents[i..];
                    break;
                }
            }
        }
        let unit = indent_unit(doc, &root);
        let nl = if doc.contains("\r\n") { "\r\n" } else { "\n" };
        let (out, put) = if missing.is_empty() {
            match obj.index(key) {
                Some(i) => {
                    let m = &obj.members[i];
                    let existing = serde_json::from_str::<Value>(&strip_jsonc(
                        &doc[m.value_start..m.value_end],
                    ))
                    .ok();
                    if existing.as_ref() == Some(value) {
                        return Ok((doc.to_string(), Put::Unchanged));
                    }
                    let text = pretty(value, &unit, depth + 1, nl)?;
                    (
                        format!("{}{text}{}", &doc[..m.value_start], &doc[m.value_end..]),
                        Put::Replaced,
                    )
                }
                None => (
                    add_member(doc, obj, key, value, &unit, depth, nl)?,
                    Put::Added,
                ),
            }
        } else {
            let mut inner = serde_json::json!({ key: value });
            for p in missing[1..].iter().rev() {
                inner = serde_json::json!({ *p: inner });
            }
            (
                add_member(doc, obj, missing[0], &inner, &unit, depth, nl)?,
                Put::Added,
            )
        };
        let check = parse(&out).map_err(|e| format!("the edit would break the file: {e}"))?;
        let mut full: Vec<&str> = parents.to_vec();
        full.push(key);
        if !check.lookup(&full) {
            return Err("the edit did not leave the entry in the file".into());
        }
        Ok((out, put))
    }

    fn indent_unit(doc: &str, root: &Object) -> String {
        root.members
            .first()
            .and_then(|m| {
                let ls = doc[..m.key_start].rfind('\n').map_or(0, |i| i + 1);
                let lead = &doc[ls..m.key_start];
                (!lead.is_empty() && lead.trim().is_empty()).then(|| lead.to_string())
            })
            .unwrap_or_else(|| "  ".to_string())
    }

    /// `value` as JSON text indented by `unit`, every line after the first
    /// pushed in `depth` more steps, lines joined with `nl`. (serde_json's
    /// pretty printer indents by two spaces; indentation is the only leading
    /// whitespace in its output, since strings never hold a raw newline.)
    fn pretty(value: &Value, unit: &str, depth: usize, nl: &str) -> Result<String, String> {
        let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
        let pad = unit.repeat(depth);
        let lines: Vec<String> = text
            .split('\n')
            .map(|line| {
                let n = line.len() - line.trim_start_matches(' ').len();
                format!("{}{}", unit.repeat(n / 2), &line[n..])
            })
            .collect();
        Ok(lines.join(&format!("{nl}{pad}")))
    }

    fn add_member(
        doc: &str,
        obj: &Object,
        key: &str,
        value: &Value,
        unit: &str,
        depth: usize,
        nl: &str,
    ) -> Result<String, String> {
        let key_json = serde_json::to_string(key).map_err(|e| e.to_string())?;
        let inner_pad = unit.repeat(depth + 1);
        let outer_pad = unit.repeat(depth);
        let member = format!("{key_json}: {}", pretty(value, unit, depth + 1, nl)?);
        let one_line = !doc[obj.open..obj.close].contains('\n');
        match obj.members.last() {
            None => {
                let between = &doc[obj.open + 1..obj.close];
                if between.trim().is_empty() {
                    Ok(format!(
                        "{}{nl}{inner_pad}{member}{nl}{outer_pad}{}",
                        &doc[..obj.open + 1],
                        &doc[obj.close..]
                    ))
                } else {
                    Ok(format!(
                        "{}{nl}{inner_pad}{member}{}",
                        &doc[..obj.open + 1],
                        &doc[obj.open + 1..]
                    ))
                }
            }
            Some(last) if one_line => {
                let compact = format!("{key_json}: {value}");
                let at = last.comma.map_or(last.value_end, |c| c + 1);
                let sep = if last.comma.is_some() { " " } else { ", " };
                Ok(format!("{}{sep}{compact}{}", &doc[..at], &doc[at..]))
            }
            Some(last) => match last.comma {
                Some(c) => {
                    let at = line_rest_end(doc, c + 1);
                    Ok(format!(
                        "{}{nl}{inner_pad}{member},{}",
                        &doc[..at],
                        &doc[at..]
                    ))
                }
                None => {
                    let at = line_rest_end(doc, last.value_end);
                    Ok(format!(
                        "{},{}{nl}{inner_pad}{member}{}",
                        &doc[..last.value_end],
                        &doc[last.value_end..at],
                        &doc[at..]
                    ))
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    type Calls = Arc<Mutex<Vec<Vec<String>>>>;
    type Replies = Arc<Mutex<HashMap<String, String>>>;

    struct Fake {
        root: PathBuf,
        calls: Calls,
        replies: Replies,
    }

    impl Fake {
        fn calls(&self) -> Vec<Vec<String>> {
            self.calls.lock().unwrap().clone()
        }
        fn called(&self, argv: &[&str]) -> bool {
            self.calls().iter().any(|c| c == argv)
        }
        fn reply(&self, argv: &str, out: &str) {
            self.replies.lock().unwrap().insert(argv.into(), out.into());
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn temp_root() -> PathBuf {
        let base = std::env::var_os("TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let p = base.join(format!("pd-install-{}", unique_suffix()));
        std::fs::create_dir_all(&p).unwrap();
        std::fs::canonicalize(&p).unwrap()
    }

    /// An installer over a fresh fake home, with `tools` "on PATH" and a
    /// runner that records each call as [program name, args...].
    fn setup(tools: &[&'static str]) -> (Installer, Fake) {
        let root = temp_root();
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let calls: Calls = Arc::default();
        let replies: Replies = Arc::default();
        {
            let mut r = replies.lock().unwrap();
            r.insert("claude plugin marketplace list --json".into(), "[]".into());
            r.insert("claude plugin list --json".into(), "[]".into());
            r.insert(
                "codex plugin marketplace list".into(),
                "No plugin marketplaces configured.\n".into(),
            );
            r.insert(
                "codex plugin list --json".into(),
                r#"{"installed":[]}"#.into(),
            );
        }
        let (c, r) = (calls.clone(), replies.clone());
        let run: Runner = Box::new(move |program: &Path, args: &[String]| {
            let mut argv = vec![program.file_name().unwrap().to_string_lossy().into_owned()];
            argv.extend(args.iter().cloned());
            let key = argv.join(" ");
            c.lock().unwrap().push(argv);
            Ok(r.lock().unwrap().get(&key).cloned().unwrap_or_default())
        });
        let tools: Vec<&'static str> = tools.to_vec();
        let look_path: LookPath = Box::new(move |name: &str| {
            tools
                .contains(&name)
                .then(|| PathBuf::from("/fake/bin").join(name))
        });
        let inst = Installer {
            data_dir: home.join(".config/vitruvian/pagerduty-mcp"),
            config_home: None,
            desktop_dir: Some(root.join("Claude")),
            command: root.join("bin/pdctl"),
            plugin: plugin_files(),
            run,
            look_path,
            home,
        };
        (
            inst,
            Fake {
                root,
                calls,
                replies,
            },
        )
    }

    fn read_json(p: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    fn outcomes(results: &[InstallResult]) -> Vec<(Agent, Outcome)> {
        results
            .iter()
            .map(|r| (r.agent, r.outcome.clone()))
            .collect()
    }

    fn one(results: Vec<InstallResult>) -> InstallResult {
        assert_eq!(results.len(), 1, "{results:?}");
        results.into_iter().next().unwrap()
    }

    #[test]
    fn install_parse_agents() {
        assert_eq!(parse_agents("").unwrap(), ALL.to_vec());
        assert_eq!(parse_agents(" all ").unwrap(), ALL.to_vec());
        assert_eq!(
            parse_agents("claude-code, Gemini-CLI ,claude-code,gemini").unwrap(),
            vec![Agent::ClaudeCode, Agent::Gemini]
        );
        assert_eq!(
            parse_agents("claude-desktop,opencode").unwrap(),
            vec![Agent::ClaudeDesktop, Agent::OpenCode]
        );
        assert!(parse_agents("cursor")
            .unwrap_err()
            .contains("unknown agent \"cursor\""));
        assert_eq!(parse_agents(" , ").unwrap_err(), "no agents given");
        for a in ALL {
            assert_eq!(parse_agents(a.id()).unwrap(), vec![a]);
            assert!(!a.title().is_empty());
        }
    }

    #[test]
    fn install_plugin_files_and_json() {
        let files = plugin_files();
        assert_eq!(files.len(), 20);
        for (p, c) in &files {
            assert!(!c.is_empty(), "{p} is empty");
        }
        let names = |prefix: &str| files.iter().filter(|(p, _)| p.starts_with(prefix)).count();
        assert_eq!(names("skills/"), 3);
        assert_eq!(names("sidecars/panel/"), 10);
        let mcp: Value = serde_json::from_str(
            files
                .iter()
                .find(|(p, _)| *p == "mcp_config.json")
                .unwrap()
                .1,
        )
        .unwrap();
        assert!(mcp["mcpServers"].get(ANTIGRAVITY_SERVER).is_some());
        let r = InstallResult {
            agent: Agent::ClaudeDesktop,
            outcome: Outcome::Skipped,
            detail: "x".into(),
        };
        assert_eq!(
            r.to_json(),
            json!({"agent": "claude-desktop", "title": "Claude Desktop", "outcome": "skipped", "detail": "x"})
        );
    }

    #[test]
    fn install_antigravity_round_trip() {
        let (inst, fake) = setup(&[]);
        std::fs::create_dir_all(inst.home.join(".gemini")).unwrap();
        let cmd = inst.command.to_str().unwrap().to_string();
        let r = one(inst.install(&[Agent::Antigravity]));
        assert_eq!(r.outcome, Outcome::Installed, "{}", r.detail);
        let dir = inst.home.join(".gemini/config/plugins").join(NAME);
        assert_eq!(read_json(&dir.join("plugin.json"))["name"], NAME);
        assert_eq!(
            read_json(&dir.join("mcp_config.json")),
            json!({"mcpServers": {"pagerduty": {"command": cmd, "args": ["mcp"]}}})
        );
        let sidecar = read_json(&dir.join("sidecars/panel/sidecar.json"));
        assert_eq!(sidecar["args"], json!(["main.mjs", "--pdctl", cmd]));
        assert_eq!(sidecar["command"], "node");
        for f in [
            "icon.svg",
            "rules/AGENTS.md",
            "skills/pagerduty-triage/SKILL.md",
            "skills/pagerduty-setup/SKILL.md",
            "skills/pagerduty-runbook-author/SKILL.md",
            "sidecars/panel/main.mjs",
            "sidecars/panel/lib/watcher.mjs",
        ] {
            assert!(dir.join(f).is_file(), "{f} missing");
        }
        // Again: replaces its own folder.
        assert_eq!(
            one(inst.install(&[Agent::Antigravity])).outcome,
            Outcome::Installed
        );
        // No temporary folders left beside it.
        let leftovers: Vec<_> = std::fs::read_dir(dir.parent().unwrap()).unwrap().collect();
        assert_eq!(leftovers.len(), 1);

        let r = one(inst.uninstall(&[Agent::Antigravity]));
        assert_eq!(r.outcome, Outcome::Removed, "{}", r.detail);
        assert!(!dir.exists());
        assert_eq!(
            one(inst.uninstall(&[Agent::Antigravity])).outcome,
            Outcome::Skipped
        );
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn install_antigravity_refuses_foreign_folder_and_link() {
        let (inst, _fake) = setup(&["agy"]);
        let dir = inst.home.join(".gemini/config/plugins").join(NAME);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("plugin.json"), r#"{"name":"someone-else"}"#).unwrap();
        let r = one(inst.install(&[Agent::Antigravity]));
        assert_eq!(r.outcome, Outcome::Failed);
        assert!(r.detail.contains("is not this plugin"), "{}", r.detail);
        assert_eq!(
            one(inst.uninstall(&[Agent::Antigravity])).outcome,
            Outcome::Failed
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("plugin.json")).unwrap(),
            r#"{"name":"someone-else"}"#
        );

        std::fs::remove_dir_all(&dir).unwrap();
        let elsewhere = inst.home.join("checkout");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(
            elsewhere.join("plugin.json"),
            format!(r#"{{"name":"{NAME}"}}"#),
        )
        .unwrap();
        std::os::unix::fs::symlink(&elsewhere, &dir).unwrap();
        let r = one(inst.install(&[Agent::Antigravity]));
        assert_eq!(r.outcome, Outcome::Failed);
        assert!(r.detail.contains("is a link"), "{}", r.detail);
        assert!(std::fs::symlink_metadata(&dir)
            .unwrap()
            .file_type()
            .is_symlink());
    }

    const DESKTOP_CONFIG: &str = r#"{
  // servers I added by hand
  "mcpServers": {
    "other": {
      "command": "/usr/local/bin/other",
      "args": []
    } // keep me
  },
  "theme": "dark"
}
"#;

    #[test]
    fn install_claude_desktop_jsonc_splice() {
        let (inst, _fake) = setup(&[]);
        let ddir = inst.desktop_dir.clone().unwrap();
        std::fs::create_dir_all(&ddir).unwrap();
        let file = ddir.join("claude_desktop_config.json");
        std::fs::write(&file, DESKTOP_CONFIG).unwrap();
        let cmd = inst.command.to_str().unwrap().to_string();

        let r = one(inst.install(&[Agent::ClaudeDesktop]));
        assert_eq!(r.outcome, Outcome::Installed, "{}", r.detail);
        assert!(r.detail.starts_with("added"), "{}", r.detail);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("// servers I added by hand"), "{text}");
        assert!(text.contains("}, // keep me"), "{text}");
        assert!(text.contains("\"theme\": \"dark\""), "{text}");
        let v: Value = serde_json::from_str(&jsonc::strip_jsonc(&text)).unwrap();
        assert_eq!(
            v["mcpServers"][NAME],
            json!({"command": cmd, "args": ["mcp"]})
        );
        assert_eq!(v["mcpServers"]["other"]["command"], "/usr/local/bin/other");

        let r = one(inst.install(&[Agent::ClaudeDesktop]));
        assert_eq!(r.outcome, Outcome::Installed);
        assert!(r.detail.contains("already set"), "{}", r.detail);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);

        let r = one(inst.uninstall(&[Agent::ClaudeDesktop]));
        assert_eq!(r.outcome, Outcome::Removed, "{}", r.detail);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), DESKTOP_CONFIG);
        assert_eq!(
            one(inst.uninstall(&[Agent::ClaudeDesktop])).outcome,
            Outcome::Skipped
        );
    }

    #[test]
    fn install_claude_desktop_new_file_and_refuses_foreign_entry() {
        let (inst, _fake) = setup(&[]);
        let ddir = inst.desktop_dir.clone().unwrap();
        // Not run yet: skipped.
        assert_eq!(
            one(inst.install(&[Agent::ClaudeDesktop])).outcome,
            Outcome::Skipped
        );
        std::fs::create_dir_all(&ddir).unwrap();
        let file = ddir.join("claude_desktop_config.json");
        // No config yet: one is written.
        assert_eq!(
            one(inst.install(&[Agent::ClaudeDesktop])).outcome,
            Outcome::Installed
        );
        assert_eq!(read_json(&file)["mcpServers"][NAME]["args"], json!(["mcp"]));

        let foreign = format!(
            "{{\n  \"mcpServers\": {{\n    \"{NAME}\": {{ \"command\": \"npx\", \"args\": [\"pd-mcp\"] }}\n  }}\n}}\n"
        );
        std::fs::write(&file, &foreign).unwrap();
        let r = one(inst.install(&[Agent::ClaudeDesktop]));
        assert_eq!(r.outcome, Outcome::Failed);
        assert!(r.detail.contains("did not write"), "{}", r.detail);
        let r = one(inst.uninstall(&[Agent::ClaudeDesktop]));
        assert_eq!(r.outcome, Outcome::Skipped);
        assert!(r.detail.contains("not written by pdctl"), "{}", r.detail);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), foreign);
    }

    #[test]
    fn install_cli_agents_record_argv() {
        let (inst, fake) = setup(&["claude", "codex", "gemini", "opencode"]);
        let cmd = inst.command.to_str().unwrap().to_string();
        let id = format!("{NAME}@{NAME}");
        let results = inst.install(&[
            Agent::ClaudeCode,
            Agent::Codex,
            Agent::Gemini,
            Agent::OpenCode,
        ]);
        for r in &results {
            assert_eq!(r.outcome, Outcome::Installed, "{:?}: {}", r.agent, r.detail);
        }
        let claude_dir = inst.data_dir.join("agents/claude-code");
        let codex_dir = inst.data_dir.join("agents/codex");
        let gemini_dir = inst.data_dir.join("agents/gemini");
        assert!(fake.called(&[
            "claude",
            "plugin",
            "marketplace",
            "add",
            claude_dir.to_str().unwrap()
        ]));
        assert!(fake.called(&["claude", "plugin", "install", &id, "--scope", "user"]));
        assert!(fake.called(&[
            "codex",
            "plugin",
            "marketplace",
            "add",
            codex_dir.to_str().unwrap()
        ]));
        assert!(fake.called(&["codex", "plugin", "add", &id]));
        assert!(fake.called(&[
            "gemini",
            "extensions",
            "link",
            "--consent",
            gemini_dir.to_str().unwrap()
        ]));
        assert!(fake.called(&["opencode", "mcp", "add", "--global", NAME, "--", &cmd, "mcp"]));

        // Claude Code marketplace.
        let market = read_json(&claude_dir.join(".claude-plugin/marketplace.json"));
        assert_eq!(market["name"], NAME);
        assert_eq!(market["plugins"][0]["source"], "./plugin");
        assert_eq!(market["owner"]["name"], "VitruvianSoftware");
        assert_eq!(
            read_json(&claude_dir.join("plugin/.mcp.json"))["mcpServers"][NAME]["command"],
            cmd
        );
        assert!(claude_dir
            .join("plugin/.claude-plugin/plugin.json")
            .is_file());
        assert!(claude_dir
            .join("plugin/skills/pagerduty-triage/SKILL.md")
            .is_file());
        // Codex marketplace.
        let cm = read_json(&codex_dir.join(".agents/plugins/marketplace.json"));
        assert_eq!(
            cm["plugins"][0]["source"]["path"],
            format!("./plugins/{NAME}")
        );
        let cp = codex_dir.join("plugins").join(NAME);
        assert_eq!(
            read_json(&cp.join(".mcp.json"))["mcpServers"][NAME]["command"],
            cmd
        );
        assert!(cp.join(".codex-plugin/plugin.json").is_file());
        assert!(cp.join("skills/pagerduty-setup/SKILL.md").is_file());
        // Gemini extension.
        let ext = read_json(&gemini_dir.join("gemini-extension.json"));
        assert_eq!(ext["name"], NAME);
        assert_eq!(
            ext["version"],
            option_env!("CARGO_PKG_VERSION").unwrap_or("0.1.0")
        );
        assert_eq!(ext["contextFileName"], "GEMINI.md");
        assert_eq!(
            ext["mcpServers"][NAME],
            json!({"command": cmd, "args": ["mcp"]})
        );
        assert_eq!(
            std::fs::read_to_string(gemini_dir.join("GEMINI.md")).unwrap(),
            include_str!("../plugin/rules/AGENTS.md")
        );
        assert!(gemini_dir.join(SKILL_MARKER).is_file());
        // OpenCode skills, each with the marker.
        let skills = inst.home.join(".config/opencode/skills");
        for s in [
            "pagerduty-setup",
            "pagerduty-triage",
            "pagerduty-runbook-author",
        ] {
            assert!(skills.join(s).join("SKILL.md").is_file(), "{s}");
            assert!(skills.join(s).join(SKILL_MARKER).is_file(), "{s}");
        }

        // Now the agents report the plugin as registered and installed.
        fake.reply(
            "claude plugin marketplace list --json",
            &json!([{"name": NAME, "path": claude_dir}]).to_string(),
        );
        fake.reply(
            "claude plugin list --json",
            &json!([{"id": id, "scope": "user"}]).to_string(),
        );
        fake.reply(
            "codex plugin marketplace list",
            &format!(
                "MARKETPLACE              PATH\n{NAME}  {}\n",
                codex_dir.display()
            ),
        );
        fake.reply(
            "codex plugin list --json",
            &json!({"installed": [{"pluginId": id}]}).to_string(),
        );
        let ext_link = inst.home.join(".gemini/extensions").join(NAME);
        std::fs::create_dir_all(ext_link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&gemini_dir, &ext_link).unwrap();
        // A reinstall with Gemini already linked to us does not relink.
        let before = fake.calls().len();
        assert_eq!(
            one(inst.install(&[Agent::Gemini])).outcome,
            Outcome::Installed
        );
        assert_eq!(fake.calls().len(), before);
        // OpenCode's config holds our server and someone else's.
        let oc = inst.home.join(".config/opencode/opencode.jsonc");
        std::fs::write(
            &oc,
            format!(
                "{{\n  // mine\n  \"mcp\": {{\n    \"other\": {{ \"type\": \"local\" }},\n    \"{NAME}\": {{ \"type\": \"local\", \"command\": [\"{cmd}\", \"mcp\"] }}\n  }}\n}}\n"
            ),
        )
        .unwrap();

        let results = inst.uninstall(&[
            Agent::ClaudeCode,
            Agent::Codex,
            Agent::Gemini,
            Agent::OpenCode,
        ]);
        for r in &results {
            assert_eq!(r.outcome, Outcome::Removed, "{:?}: {}", r.agent, r.detail);
        }
        assert!(fake.called(&["claude", "plugin", "uninstall", &id, "--scope", "user"]));
        assert!(fake.called(&["claude", "plugin", "marketplace", "remove", NAME]));
        assert!(fake.called(&["codex", "plugin", "remove", &id]));
        assert!(fake.called(&["codex", "plugin", "marketplace", "remove", NAME]));
        assert!(fake.called(&["gemini", "extensions", "uninstall", NAME]));
        assert!(!claude_dir.exists() && !codex_dir.exists() && !gemini_dir.exists());
        assert!(!inst.data_dir.join("agents").exists());
        for s in [
            "pagerduty-setup",
            "pagerduty-triage",
            "pagerduty-runbook-author",
        ] {
            assert!(!skills.join(s).exists(), "{s}");
        }
        let left = std::fs::read_to_string(&oc).unwrap();
        assert!(
            left.contains("// mine") && left.contains("\"other\""),
            "{left}"
        );
        assert!(!left.contains(NAME), "{left}");
    }

    /// After pdctl upgrades, `pdctl install` again must move Claude Code to
    /// the new plugin version: re-read the marketplace and update the
    /// plugin, not `plugin install`, which keeps the cached version.
    #[test]
    fn install_claude_reinstall_refreshes_marketplace_and_updates_plugin() {
        let (inst, fake) = setup(&["claude"]);
        let id = format!("{NAME}@{NAME}");
        let claude_dir = inst.data_dir.join("agents/claude-code");
        let refresh = ["claude", "plugin", "marketplace", "update", NAME];
        let update = ["claude", "plugin", "update", &id, "--scope", "user"];
        let install = ["claude", "plugin", "install", &id, "--scope", "user"];

        // First install: nothing registered, so add and install.
        let r = one(inst.install(&[Agent::ClaudeCode]));
        assert_eq!(r.outcome, Outcome::Installed, "{}", r.detail);
        assert!(fake.called(&install));
        assert!(!fake.called(&refresh) && !fake.called(&update));

        // Claude Code now has the marketplace at our folder and the plugin.
        fake.reply(
            "claude plugin marketplace list --json",
            &json!([{"name": NAME, "path": claude_dir}]).to_string(),
        );
        fake.reply(
            "claude plugin list --json",
            &json!([{"id": id, "scope": "user"}]).to_string(),
        );
        let before = fake.calls().len();
        let r = one(inst.install(&[Agent::ClaudeCode]));
        assert_eq!(r.outcome, Outcome::Installed, "{}", r.detail);
        assert!(r.detail.contains("(updated)"), "{}", r.detail);
        let again: Vec<Vec<String>> = fake.calls()[before..].to_vec();
        let pos = |argv: &[&str]| again.iter().position(|c| c == argv);
        let (Some(r_at), Some(u_at)) = (pos(&refresh), pos(&update)) else {
            panic!("expected a marketplace refresh and a plugin update, got {again:?}");
        };
        assert!(r_at < u_at, "refresh must come before update: {again:?}");
        assert_eq!(
            pos(&install),
            None,
            "reinstall must not `plugin install`: {again:?}"
        );
        assert!(
            !again
                .iter()
                .any(|c| c.get(3).map(String::as_str) == Some("add")),
            "the marketplace must not be added again: {again:?}"
        );

        // Registered here but the plugin was uninstalled by hand: refresh,
        // then install.
        fake.reply("claude plugin list --json", "[]");
        let before = fake.calls().len();
        let r = one(inst.install(&[Agent::ClaudeCode]));
        assert_eq!(r.outcome, Outcome::Installed, "{}", r.detail);
        let again: Vec<Vec<String>> = fake.calls()[before..].to_vec();
        assert!(again.iter().any(|c| c == &refresh), "{again:?}");
        assert!(again.iter().any(|c| c == &install), "{again:?}");
        assert!(!again.iter().any(|c| c == &update), "{again:?}");
    }

    #[test]
    fn install_opencode_refuses_foreign_skill() {
        let (inst, fake) = setup(&["opencode"]);
        let theirs = inst.home.join(".config/opencode/skills/pagerduty-triage");
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::write(theirs.join("SKILL.md"), "mine").unwrap();
        let r = one(inst.install(&[Agent::OpenCode]));
        assert_eq!(r.outcome, Outcome::Failed);
        assert!(r.detail.contains("not this plugin's skill"), "{}", r.detail);
        // Nothing was changed, the config included.
        assert!(fake.calls().is_empty());
        assert_eq!(
            std::fs::read_to_string(theirs.join("SKILL.md")).unwrap(),
            "mine"
        );
    }

    #[test]
    fn install_skipped_when_tools_missing() {
        let (inst, fake) = setup(&[]);
        let results = inst.install(&ALL);
        assert_eq!(
            outcomes(&results),
            ALL.iter()
                .map(|a| (*a, Outcome::Skipped))
                .collect::<Vec<_>>()
        );
        let results = inst.uninstall(&ALL);
        assert_eq!(
            outcomes(&results),
            ALL.iter()
                .map(|a| (*a, Outcome::Skipped))
                .collect::<Vec<_>>()
        );
        assert!(fake.calls().is_empty());
        assert!(!inst.home.join(".gemini").exists());
        assert!(!inst.data_dir.exists());
    }

    #[test]
    fn install_requires_absolute_paths() {
        let (mut inst, fake) = setup(&["claude", "agy"]);
        inst.command = PathBuf::from("pdctl");
        for r in inst.install(&[Agent::ClaudeCode, Agent::Antigravity]) {
            assert_eq!(r.outcome, Outcome::Failed);
            assert!(r.detail.contains("must be absolute"), "{}", r.detail);
        }
        assert!(fake.calls().is_empty());
        inst.data_dir = PathBuf::from("relative/dir");
        let r = one(inst.uninstall(&[Agent::ClaudeCode]));
        assert_eq!(r.outcome, Outcome::Failed);
        assert!(
            r.detail.contains("pdctl folder must be an absolute path"),
            "{}",
            r.detail
        );
    }

    #[test]
    fn install_jsonc_put_and_remove() {
        let (doc, put) = jsonc::put_member("{}", &["mcpServers"], "x", &json!({"a": 1})).unwrap();
        assert_eq!(put, jsonc::Put::Added);
        assert_eq!(
            serde_json::from_str::<Value>(&doc).unwrap(),
            json!({"mcpServers": {"x": {"a": 1}}})
        );
        let tabbed = "{\n\t\"mcpServers\": {\n\t\t\"y\": 1\n\t}\n}\n";
        let (doc, _) = jsonc::put_member(tabbed, &["mcpServers"], "x", &json!({"a": 1})).unwrap();
        assert!(
            doc.contains("\n\t\t\"x\": {\n\t\t\t\"a\": 1\n\t\t}\n"),
            "{doc:?}"
        );
        let (back, removed) = jsonc::remove_member(&doc, &["mcpServers", "x"]).unwrap();
        assert!(removed);
        assert_eq!(back, tabbed);
        assert!(jsonc::put_member("not json", &["a"], "b", &json!(1)).is_err());
    }

    /// What `gemini extensions link <source>` leaves behind: a real folder
    /// holding only `.gemini-extension-install.json`.
    fn gemini_link_folder(inst: &Installer, source: &Path) -> PathBuf {
        let ext = inst.home.join(".gemini/extensions").join(NAME);
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(
            ext.join(GEMINI_INSTALL_METADATA),
            json!({"source": source, "type": "link"}).to_string(),
        )
        .unwrap();
        ext
    }

    #[test]
    fn gemini_reinstall_over_gemini_link_folder_is_idempotent() {
        let (inst, fake) = setup(&["gemini"]);
        // First install: nothing there yet, so pdctl links.
        assert_eq!(
            one(inst.install(&[Agent::Gemini])).outcome,
            Outcome::Installed
        );
        let source = inst.data_dir.join("agents/gemini");
        let link = [
            "gemini",
            "extensions",
            "link",
            "--consent",
            source.to_str().unwrap(),
        ];
        assert!(fake.called(&link));
        // Gemini CLI then writes its link folder pointing at our source.
        let ext = gemini_link_folder(&inst, &source);

        // Second install succeeds, refreshes the source and does not relink.
        let before = fake.calls().len();
        let r = one(inst.install(&[Agent::Gemini]));
        assert_eq!(r.outcome, Outcome::Installed, "{}", r.detail);
        assert_eq!(fake.calls().len(), before);
        assert!(source.join("gemini-extension.json").is_file());
        assert!(ext.join(GEMINI_INSTALL_METADATA).is_file());

        // And uninstall accepts it too.
        let r = one(inst.uninstall(&[Agent::Gemini]));
        assert_eq!(r.outcome, Outcome::Removed, "{}", r.detail);
        assert!(fake.called(&["gemini", "extensions", "uninstall", NAME]));
    }

    #[test]
    fn gemini_link_folder_accepts_unnormalised_source_path() {
        let (inst, _fake) = setup(&["gemini"]);
        let source = inst.data_dir.join("agents/gemini");
        std::fs::create_dir_all(&source).unwrap();
        let roundabout = inst.data_dir.join("agents/../agents/gemini");
        let ext = gemini_link_folder(&inst, &roundabout);
        assert_eq!(check_gemini_owned(&ext, &source), Ok(true));
    }

    #[test]
    fn gemini_refuses_folders_that_are_not_pdctl_links() {
        let (inst, fake) = setup(&["gemini"]);
        let source = inst.data_dir.join("agents/gemini");
        std::fs::create_dir_all(&source).unwrap();
        let other = inst.home.join("someone-elses-extension");
        std::fs::create_dir_all(&other).unwrap();
        let ext = inst.home.join(".gemini/extensions").join(NAME);

        let cases: Vec<(&str, Vec<(&str, String)>)> = vec![
            ("empty folder", vec![]),
            ("user files only", vec![("notes.md", "mine".into())]),
            (
                "link to another source",
                vec![(
                    GEMINI_INSTALL_METADATA,
                    json!({"type": "link", "source": other}).to_string(),
                )],
            ),
            (
                "our source but a copied install",
                vec![(
                    GEMINI_INSTALL_METADATA,
                    json!({"type": "local", "source": source}).to_string(),
                )],
            ),
            (
                "git install",
                vec![(
                    GEMINI_INSTALL_METADATA,
                    json!({"type": "git", "source": "https://example.com/x.git"}).to_string(),
                )],
            ),
            (
                "relative source",
                vec![(
                    GEMINI_INSTALL_METADATA,
                    json!({"type": "link", "source": "agents/gemini"}).to_string(),
                )],
            ),
            (
                "no source",
                vec![(GEMINI_INSTALL_METADATA, json!({"type": "link"}).to_string())],
            ),
            (
                "unparseable metadata",
                vec![(GEMINI_INSTALL_METADATA, "{not json".into())],
            ),
            (
                "our link plus user files",
                vec![
                    (
                        GEMINI_INSTALL_METADATA,
                        json!({"type": "link", "source": source}).to_string(),
                    ),
                    ("notes.md", "mine".into()),
                ],
            ),
        ];
        for (name, files) in cases {
            let _ = std::fs::remove_dir_all(&ext);
            std::fs::create_dir_all(&ext).unwrap();
            for (f, body) in &files {
                std::fs::write(ext.join(f), body).unwrap();
            }
            let before = fake.calls().len();
            let r = one(inst.install(&[Agent::Gemini]));
            assert_eq!(r.outcome, Outcome::Failed, "{name}: {}", r.detail);
            assert!(
                r.detail.contains("was not installed by pdctl"),
                "{name}: {}",
                r.detail
            );
            // Nothing was run against Gemini and the folder was left alone.
            assert_eq!(fake.calls().len(), before, "{name}");
            for (f, body) in &files {
                assert_eq!(
                    &std::fs::read_to_string(ext.join(f)).unwrap(),
                    body,
                    "{name}"
                );
            }
            let r = one(inst.uninstall(&[Agent::Gemini]));
            assert_eq!(r.outcome, Outcome::Failed, "{name}: {}", r.detail);
            assert!(ext.is_dir(), "{name}");
        }
    }

    #[test]
    fn gemini_refuses_metadata_that_is_a_symlink_or_folder() {
        let (inst, _fake) = setup(&["gemini"]);
        let source = inst.data_dir.join("agents/gemini");
        std::fs::create_dir_all(&source).unwrap();
        let ext = inst.home.join(".gemini/extensions").join(NAME);
        std::fs::create_dir_all(&ext).unwrap();
        // A metadata "file" that is a folder.
        std::fs::create_dir_all(ext.join(GEMINI_INSTALL_METADATA)).unwrap();
        assert!(check_gemini_owned(&ext, &source).is_err());
        // A metadata symlink to a file that would otherwise match.
        std::fs::remove_dir_all(ext.join(GEMINI_INSTALL_METADATA)).unwrap();
        let elsewhere = inst.home.join("meta.json");
        std::fs::write(
            &elsewhere,
            json!({"type": "link", "source": source}).to_string(),
        )
        .unwrap();
        std::os::unix::fs::symlink(&elsewhere, ext.join(GEMINI_INSTALL_METADATA)).unwrap();
        assert!(check_gemini_owned(&ext, &source).is_err());
    }
}
