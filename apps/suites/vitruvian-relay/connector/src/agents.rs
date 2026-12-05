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

//! `vrelay agents install|uninstall`: sets the plugin (`plugin/`, built into
//! the binary) up in the AI agents on this Mac (Claude Code, Claude Desktop,
//! Codex, Antigravity, OpenCode) and takes it out again.
//!
//! Every agent gets the same skills and the same MCP server, `vrelay mcp`,
//! pointed at the absolute path of the vrelay doing the install, so no agent
//! depends on `PATH`. Where an agent has its own installer (Claude Code's
//! plugin commands, `codex plugin`, `opencode mcp add`) it is used, so
//! those agents' settings change through their own tools; otherwise the plugin
//! folder is written directly. Claude Desktop has no installer for this, so its
//! `claude_desktop_config.json` gets one `mcpServers` entry added, every other
//! byte left alone. Uninstall also edits OpenCode's and Claude Desktop's config
//! files, removing only this plugin's entry. A folder, link, marketplace or extension
//! that is not this plugin's is never overwritten or removed, and a vrelay
//! inside a build or temporary folder is never written into an agent.
//!
//! Ported from the Tesla plugin's installer
//! (`apps/mcp/vitruvian-tesla-mcp/internal/agents`). Gemini CLI (deprecated by
//! Google) is no longer set up; an install clears the extension an earlier
//! vrelay left in it (`gemini_cleanup`). Nothing here touches launchd or the
//! connector's own sign-in or rules.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};

use crate::config::Config;
use crate::jsonc;
use crate::proc::output_within;
use crate::Result;

/// The plugin's name in every agent, and the MCP server's name: the
/// repository's convention (`vitruvian-<product>-mcp`, as `vitruvian-tesla-mcp`
/// and `vitruvian-slack-mcp`), for the product's current name, Vitruvian
/// Desktop Relay.
pub const NAME: &str = "vitruvian-desktop-relay-mcp";

/// The MCP server's key in Antigravity's plugin folder (`mcp_config.json`,
/// shipped and written by `agents install`). Antigravity names each tool
/// `mcp_<plugin>_<server>_<tool>` and drops any name over 64 characters, so
/// with the plugin called [`NAME`] a server key of the same name left four
/// characters for the tool and every tool was dropped. Only this key is short:
/// the plugin keeps [`NAME`], and every other agent keeps [`NAME`] as its
/// server key too. A test holds the longest tool name to the limit.
pub const ANTIGRAVITY_SERVER: &str = "vrelay";

/// What it was called before: `vrelay agents install` removes what an earlier
/// version wrote under this name, so nothing is listed twice.
pub const LEGACY_NAME: &str = "vitruvian-relay";

/// The title every manifest and registry entry shows.
pub const TITLE: &str = "Vitruvian Desktop Relay MCP";

/// The plugin folder (`connector/plugin/`), file by file. A test holds that
/// this is every file in the folder except [`NOT_EMBEDDED`].
pub const EMBEDDED: &[(&str, &str)] = &[
    (
        ".claude-plugin/plugin.json",
        include_str!("../plugin/.claude-plugin/plugin.json"),
    ),
    (
        ".codex-plugin/plugin.json",
        include_str!("../plugin/.codex-plugin/plugin.json"),
    ),
    (".mcp.json", include_str!("../plugin/.mcp.json")),
    ("mcp_config.json", include_str!("../plugin/mcp_config.json")),
    ("plugin.json", include_str!("../plugin/plugin.json")),
    (
        "skills/vrelay-control/SKILL.md",
        include_str!("../plugin/skills/vrelay-control/SKILL.md"),
    ),
    (
        "skills/vrelay-setup/SKILL.md",
        include_str!("../plugin/skills/vrelay-setup/SKILL.md"),
    ),
];

/// What of `connector/plugin/` is not built in: the Claude Desktop extension
/// (`.mcpb`), which `scripts:package` zips from that folder. `vrelay agents`
/// never writes it.
pub const NOT_EMBEDDED: &str = "claude-desktop/";

/// A plugin folder in memory: slash-separated paths and their text.
pub struct Plugin {
    files: Vec<(String, String)>,
}

impl Plugin {
    /// The folder built into this binary.
    pub fn embedded() -> Plugin {
        Plugin::from_files(EMBEDDED.iter().map(|(p, c)| (p.to_string(), c.to_string())))
    }

    pub fn from_files(files: impl IntoIterator<Item = (String, String)>) -> Plugin {
        Plugin {
            files: files.into_iter().collect(),
        }
    }

    fn read(&self, path: &str) -> Result<&str> {
        self.files
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, c)| c.as_str())
            .ok_or_else(|| format!("the plugin has no {path}"))
    }

    fn json(&self, path: &str) -> Result<Value> {
        serde_json::from_str(self.read(path)?)
            .map_err(|e| format!("reading the plugin's {path}: {e}"))
    }

    /// The skills' folder names.
    pub fn skill_names(&self) -> Result<Vec<String>> {
        let mut names: Vec<String> = Vec::new();
        for (p, _) in &self.files {
            if let Some(rest) = p.strip_prefix("skills/") {
                if let Some((name, _)) = rest.split_once('/') {
                    if !names.iter().any(|n| n == name) {
                        names.push(name.to_string());
                    }
                }
            }
        }
        if names.is_empty() {
            return Err("the plugin has no skills".into());
        }
        names.sort();
        Ok(names)
    }

    /// The files under `prefix/`, with that prefix cut off.
    fn under(&self, prefix: &str) -> Vec<(&str, &str)> {
        let prefix = format!("{prefix}/");
        self.files
            .iter()
            .filter_map(|(p, c)| p.strip_prefix(&prefix).map(|r| (r, c.as_str())))
            .collect()
    }
}

/// One of the agents vrelay knows how to set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    ClaudeCode,
    Antigravity,
    OpenCode,
    Codex,
    ClaudeDesktop,
    /// Gemini CLI, which Google deprecated: not a target any more, and not in
    /// [`ALL`]. It is only the label on what `agents install` and `uninstall`
    /// report about the extension an earlier vrelay installed there.
    Gemini,
}

/// Every supported agent, in the order results are reported.
pub const ALL: [Agent; 5] = [
    Agent::ClaudeCode,
    Agent::Antigravity,
    Agent::OpenCode,
    Agent::Codex,
    Agent::ClaudeDesktop,
];

impl Agent {
    pub fn id(self) -> &'static str {
        match self {
            Agent::ClaudeCode => "claude-code",
            Agent::Antigravity => "antigravity",
            Agent::Gemini => "gemini",
            Agent::OpenCode => "opencode",
            Agent::Codex => "codex",
            Agent::ClaudeDesktop => "claude-desktop",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Agent::ClaudeCode => "Claude Code",
            Agent::Antigravity => "Antigravity",
            Agent::Gemini => "Gemini CLI",
            Agent::OpenCode => "OpenCode",
            Agent::Codex => "Codex",
            Agent::ClaudeDesktop => "Claude Desktop",
        }
    }
}

/// Reads a comma-separated list such as `claude-code,opencode`. Empty or
/// `all` means every agent.
pub fn parse_agents(list: &str) -> Result<Vec<Agent>> {
    let list = list.trim();
    if list.is_empty() || list == "all" {
        return Ok(ALL.to_vec());
    }
    let mut out: Vec<Agent> = Vec::new();
    for part in list.split(',') {
        let part = part.trim().to_lowercase();
        if part.is_empty() {
            continue;
        }
        if part == Agent::Gemini.id() || part == "gemini-cli" {
            return Err(
                "Gemini CLI is no longer supported (Google deprecated it): use antigravity for the agy CLI. \
                 `vrelay agents install` removes a Gemini CLI extension that vrelay installed earlier"
                    .into(),
            );
        }
        let Some(a) = ALL.iter().find(|a| a.id() == part) else {
            return Err(format!(
                "unknown agent {part:?}: use claude-code, claude-desktop, codex, antigravity or opencode"
            ));
        };
        if !out.contains(a) {
            out.push(*a);
        }
    }
    if out.is_empty() {
        return Err("no agents given".into());
    }
    Ok(out)
}

/// What happened to one agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Installed,
    Removed,
    Skipped,
    Failed,
}

impl Outcome {
    pub fn word(self) -> &'static str {
        match self {
            Outcome::Installed => "installed",
            Outcome::Removed => "removed",
            Outcome::Skipped => "skipped",
            Outcome::Failed => "failed",
        }
    }
}

/// The outcome for one agent, with a line of detail for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub agent: Agent,
    pub outcome: Outcome,
    pub detail: String,
}

/// Runs a program and returns what it printed. A failure's error carries what
/// the program said.
pub trait Runner {
    fn run(&self, program: &Path, args: &[&str]) -> Result<String>;
}

/// How long one agent command may take.
const RUN_LIMIT: Duration = Duration::from_secs(120);

/// Runs real programs, each with a two-minute limit, as the person whose
/// folders these are: `HOME` (and `XDG_CONFIG_HOME`) are the installer's.
pub struct ExecRunner {
    pub home: PathBuf,
    pub config_home: Option<PathBuf>,
}

impl Runner for ExecRunner {
    fn run(&self, program: &Path, args: &[&str]) -> Result<String> {
        let name = program.file_name().map_or_else(
            || program.display().to_string(),
            |n| n.to_string_lossy().into(),
        );
        let shown = format!("{name} {}", args.join(" "));
        let mut cmd = std::process::Command::new(program);
        cmd.args(args).env("HOME", &self.home);
        match &self.config_home {
            Some(c) => cmd.env("XDG_CONFIG_HOME", c),
            None => cmd.env_remove("XDG_CONFIG_HOME"),
        };
        let out = output_within(&mut cmd, RUN_LIMIT, 1 << 20)
            .map_err(|e| format!("{shown}: could not start: {e}"))?
            .ok_or_else(|| format!("{shown}: did not finish within {RUN_LIMIT:?}"))?;
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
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
}

/// Finds a program: on `PATH`, then in the folders agents' own installers
/// use. (`vrelay agents install` also runs from the installer, and from
/// launchd under `vrelay update`, where `PATH` is short.)
pub fn system_look_path(home: &Path, path_env: Option<&str>) -> impl Fn(&str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = path_env
        .map(|p| std::env::split_paths(p).collect())
        .unwrap_or_default();
    dirs.retain(|d| d.is_absolute());
    for extra in [
        home.join(".local/bin"),
        home.join("bin"),
        home.join(".claude/local"),
        home.join(".opencode/bin"),
        home.join(".bun/bin"),
        home.join(".npm-global/bin"),
        home.join(".volta/bin"),
        home.join(".local/share/mise/shims"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ] {
        dirs.push(extra);
    }
    move |name: &str| {
        use std::os::unix::fs::PermissionsExt;
        dirs.iter().map(|d| d.join(name)).find(|p| {
            std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
    }
}

/// Sets up or removes the plugin. Every field is required.
pub struct Installer<'a> {
    /// The person's home folder.
    pub home: PathBuf,
    /// `XDG_CONFIG_HOME`, if set (and absolute).
    pub config_home: Option<PathBuf>,
    /// vrelay's state folder; the Claude Code and Codex marketplaces (and the
    /// source of the Gemini CLI extension an earlier vrelay wrote) are kept in
    /// it, under `agents/`.
    pub data_dir: PathBuf,
    /// The vrelay the agents run (install only).
    pub command: PathBuf,
    pub plugin: &'a Plugin,
    /// Runs `claude`, `codex`, `opencode` and, to clear an earlier vrelay's
    /// extension, `gemini`.
    pub run: &'a dyn Runner,
    /// Finds `claude`, `codex`, `agy`, `gemini` and `opencode`.
    pub look_path: &'a dyn Fn(&str) -> Option<PathBuf>,
}

impl Installer<'_> {
    /// Sets the plugin up in each agent, and reports one result per agent.
    pub fn install(&self, agents: &[Agent]) -> Vec<Report> {
        self.each(agents, |a| {
            self.validate()?;
            // Before anything is read or changed, earlier installs included.
            self.command_str()?;
            match a {
                Agent::ClaudeCode => self.install_claude(),
                Agent::Antigravity => self.install_antigravity(),
                Agent::Gemini => Err(GEMINI_GONE.into()),
                Agent::OpenCode => self.install_opencode(),
                Agent::Codex => self.install_codex(),
                Agent::ClaudeDesktop => self.install_claude_desktop(),
            }
        })
    }

    /// Removes the plugin from each agent, and reports one result per agent.
    pub fn uninstall(&self, agents: &[Agent]) -> Vec<Report> {
        self.each(agents, |a| {
            self.validate()?;
            match a {
                Agent::ClaudeCode => self.uninstall_claude(),
                Agent::Antigravity => self.uninstall_antigravity(),
                Agent::Gemini => Err(GEMINI_GONE.into()),
                Agent::OpenCode => self.uninstall_opencode(),
                Agent::Codex => self.uninstall_codex(),
                Agent::ClaudeDesktop => self.uninstall_claude_desktop(),
            }
        })
    }

    /// Refuses relative folders: a relative data folder would make uninstall
    /// delete a folder under whatever directory it was run from.
    fn validate(&self) -> Result<()> {
        for (what, p) in [
            ("home folder", &self.home),
            ("vrelay folder", &self.data_dir),
        ] {
            if !p.is_absolute() {
                return Err(format!(
                    "the {what} must be an absolute path, got {}",
                    p.display()
                ));
            }
        }
        if let Some(c) = &self.config_home {
            if !c.is_absolute() {
                return Err(format!(
                    "the config folder must be an absolute path, got {}",
                    c.display()
                ));
            }
        }
        Ok(())
    }

    /// What to tell the person about the removal of what an earlier version
    /// wrote under [`LEGACY_NAME`]: nothing if there was nothing.
    fn legacy_note(r: &Result<(Outcome, String)>) -> Option<String> {
        match r {
            Ok((Outcome::Removed, d)) => Some(format!("removed the earlier {LEGACY_NAME} ({d})")),
            Err(e) => Some(format!("could not remove the earlier {LEGACY_NAME}: {e}")),
            _ => None,
        }
    }

    /// An uninstall that also clears the earlier name: `legacy` ran first.
    fn with_legacy(
        legacy: Result<(Outcome, String)>,
        new: Result<(Outcome, String)>,
    ) -> Result<(Outcome, String)> {
        let note = Self::legacy_note(&legacy);
        let removed = matches!(legacy, Ok((Outcome::Removed, _)));
        match (new, note) {
            (Ok((Outcome::Skipped, _)), Some(n)) if removed => Ok((Outcome::Removed, n)),
            (Ok((o, d)), Some(n)) => Ok((o, format!("{d}; {n}"))),
            (new, _) => new,
        }
    }

    fn migrate_claude(&self) -> Option<String> {
        Self::legacy_note(&self.uninstall_claude_as(LEGACY_NAME))
    }

    fn migrate_codex(&self) -> Option<String> {
        Self::legacy_note(&self.uninstall_codex_as(LEGACY_NAME))
    }

    fn migrate_antigravity(&self) -> Option<String> {
        Self::legacy_note(&self.uninstall_antigravity_as(LEGACY_NAME))
    }

    fn migrate_claude_desktop(&self) -> Option<String> {
        Self::legacy_note(&self.uninstall_claude_desktop_as(LEGACY_NAME))
    }

    fn uninstall_claude(&self) -> Result<(Outcome, String)> {
        Self::with_legacy(
            self.uninstall_claude_as(LEGACY_NAME),
            self.uninstall_claude_as(NAME),
        )
    }

    fn uninstall_codex(&self) -> Result<(Outcome, String)> {
        Self::with_legacy(
            self.uninstall_codex_as(LEGACY_NAME),
            self.uninstall_codex_as(NAME),
        )
    }

    fn uninstall_antigravity(&self) -> Result<(Outcome, String)> {
        Self::with_legacy(
            self.uninstall_antigravity_as(LEGACY_NAME),
            self.uninstall_antigravity_as(NAME),
        )
    }

    fn uninstall_claude_desktop(&self) -> Result<(Outcome, String)> {
        Self::with_legacy(
            self.uninstall_claude_desktop_as(LEGACY_NAME),
            self.uninstall_claude_desktop_as(NAME),
        )
    }

    fn each(
        &self,
        agents: &[Agent],
        mut do_one: impl FnMut(Agent) -> Result<(Outcome, String)>,
    ) -> Vec<Report> {
        agents
            .iter()
            .map(|&agent| {
                let (outcome, detail) = do_one(agent).unwrap_or_else(|e| (Outcome::Failed, e));
                Report {
                    agent,
                    outcome,
                    detail,
                }
            })
            .collect()
    }

    fn run(&self, program: &Path, args: &[&str]) -> Result<String> {
        self.run.run(program, args)
    }

    fn command_str(&self) -> Result<&str> {
        if !self.command.is_absolute() {
            return Err(format!(
                "the vrelay path must be absolute, got {}",
                self.command.display()
            ));
        }
        self.command
            .to_str()
            .ok_or_else(|| format!("{} is not UTF-8", self.command.display()))
    }

    /// The MCP server entry every agent gets.
    fn server(&self) -> Result<Value> {
        Ok(json!({"command": self.command_str()?, "args": ["mcp"]}))
    }

    fn mcp_config(&self) -> Result<Vec<u8>> {
        marshal(&json!({"mcpServers": {NAME: self.server()?}}))
    }

    /// Antigravity's: the same server under [`ANTIGRAVITY_SERVER`].
    fn antigravity_mcp_config(&self) -> Result<Vec<u8>> {
        marshal(&json!({"mcpServers": {ANTIGRAVITY_SERVER: self.server()?}}))
    }

    /// Where the Claude Code and Codex marketplaces are written (and where the
    /// Gemini CLI extension's source was).
    fn agents_dir(&self) -> PathBuf {
        self.data_dir.join("agents")
    }

    // ---- Claude Code --------------------------------------------------------

    /// A one-plugin marketplace that Claude Code reads in place.
    fn claude_dir(&self) -> PathBuf {
        self.agents_dir().join("claude-code")
    }

    fn install_claude(&self) -> Result<(Outcome, String)> {
        let Some(claude) = (self.look_path)("claude") else {
            return Ok((Outcome::Skipped, "claude is not on PATH".into()));
        };
        let dir = self.claude_dir();
        // Before anything is written or removed, the earlier name's cleanup
        // included: a marketplace of this name that vrelay did not register is
        // someone's own, as a foreign folder is for the other agents.
        let markets = self.claude_marketplaces(&claude)?;
        if let Some((_, where_)) = markets.iter().find(|(n, _)| n == NAME) {
            if !same_path(where_, &dir) {
                return Err(format!(
                    "a Claude Code marketplace named {NAME} is registered from {}, not by \
                     vrelay agents install, so it was left alone: remove it with `claude plugin \
                     marketplace remove {NAME}` and run this again",
                    where_.display()
                ));
            }
        }
        let migrated = self.migrate_claude();
        replace_dir(&dir, |tmp| self.write_claude_marketplace(tmp))?;
        let id = format!("{NAME}@{NAME}");
        let mut detail = format!("plugin {id}, read from {}", dir.display());
        if !markets.iter().any(|(n, _)| n == NAME) {
            self.run(&claude, &["plugin", "marketplace", "add", utf8(&dir)?])?;
        }
        if self.claude_plugin_installed(&claude, &id)? {
            // Already there: take the new files. The marketplace is a folder
            // that Claude Code does not re-read by itself, so ask it to.
            let refreshed = self
                .run(&claude, &["plugin", "marketplace", "update", NAME])
                .and_then(|_| self.run(&claude, &["plugin", "update", &id, "--scope", "user"]));
            if let Err(e) = refreshed {
                detail.push_str(&format!(" (could not refresh the installed copy: {e})"));
            }
        } else {
            self.run(&claude, &["plugin", "install", &id, "--scope", "user"])?;
        }
        if let Some(n) = migrated {
            detail.push_str(&format!("; {n}"));
        }
        Ok((Outcome::Installed, detail))
    }

    fn uninstall_claude_as(&self, name: &str) -> Result<(Outcome, String)> {
        let dir = self.claude_dir();
        // The folder is the one the current name uses too: only that name's
        // uninstall clears it, the earlier name's only clears its registration.
        let had_dir = name == NAME && std::fs::symlink_metadata(&dir).is_ok();
        let Some(claude) = (self.look_path)("claude") else {
            if !had_dir {
                return Ok((Outcome::Skipped, "claude is not on PATH".into()));
            }
            remove_all(&dir)?;
            let _ = std::fs::remove_dir(self.agents_dir());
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
        let ours = markets.iter().find(|(n, _)| n == name).map(|(_, p)| p);
        if let Some(where_) = ours {
            if !same_path(where_, &dir) {
                // Someone registered this plugin from elsewhere, such as a
                // repository checkout. That is theirs to remove.
                if name == NAME {
                    remove_all(&dir)?;
                }
                let _ = std::fs::remove_dir(self.agents_dir());
                return Ok((
                    Outcome::Skipped,
                    format!(
                        "registered from {}, not by vrelay agents install, so it was left alone \
                         (remove it with `claude plugin marketplace remove {name}`)",
                        where_.display()
                    ),
                ));
            }
        }
        let id = format!("{name}@{name}");
        // A plugin is only uninstalled when its marketplace is the one vrelay
        // registered (checked above), for the current name as for the earlier
        // one: a plugin of this name with no such marketplace behind it is not
        // known to be vrelay's.
        let mine = ours.is_some();
        if mine && self.claude_plugin_installed(&claude, &id)? {
            self.run(&claude, &["plugin", "uninstall", &id, "--scope", "user"])?;
            did = true;
        }
        if ours.is_some() {
            self.run(&claude, &["plugin", "marketplace", "remove", name])?;
            did = true;
        }
        if name == NAME {
            remove_all(&dir)?;
        }
        let _ = std::fs::remove_dir(self.agents_dir()); // if nothing else is in it
        if !did {
            return Ok((Outcome::Skipped, "not installed".into()));
        }
        Ok((Outcome::Removed, format!("plugin and marketplace {name}")))
    }

    /// Lays out a marketplace whose one plugin is `./plugin`, with an
    /// `.mcp.json` that runs this vrelay.
    fn write_claude_marketplace(&self, dir: &Path) -> Result<()> {
        let manifest_text = self.plugin.read(".claude-plugin/plugin.json")?;
        let manifest = self.plugin.json(".claude-plugin/plugin.json")?;
        let mut entry = json!({"name": NAME, "source": "./plugin"});
        for k in ["description", "version", "author", "license", "keywords"] {
            if let Some(v) = manifest.get(k) {
                entry[k] = v.clone();
            }
        }
        let mut market = json!({"name": NAME, "plugins": [entry]});
        if let Some(a) = manifest.get("author") {
            market["owner"] = a.clone();
        }
        write_file(
            &dir.join(".claude-plugin/marketplace.json"),
            &marshal(&market)?,
        )?;
        write_file(
            &dir.join("plugin/.claude-plugin/plugin.json"),
            manifest_text.as_bytes(),
        )?;
        write_file(&dir.join("plugin/.mcp.json"), &self.mcp_config()?)?;
        self.write_skills(&dir.join("plugin/skills"))
    }

    fn write_skills(&self, to: &Path) -> Result<()> {
        let skills = self.plugin.under("skills");
        if skills.is_empty() {
            return Err("the plugin has no skills".into());
        }
        for (rel, text) in skills {
            write_file(&to.join(rel), text.as_bytes())?;
        }
        Ok(())
    }

    /// Each registered marketplace's name and folder.
    fn claude_marketplaces(&self, claude: &Path) -> Result<Vec<(String, PathBuf)>> {
        let out = self.run(claude, &["plugin", "marketplace", "list", "--json"])?;
        let list: Vec<Value> = serde_json::from_str(out.trim())
            .map_err(|e| format!("reading `claude plugin marketplace list --json`: {e}"))?;
        Ok(list
            .iter()
            .filter_map(|m| {
                let name = m.get("name")?.as_str()?.to_string();
                let path = ["path", "installLocation"]
                    .iter()
                    .filter_map(|k| m.get(*k).and_then(Value::as_str))
                    .find(|p| !p.is_empty())
                    .unwrap_or("");
                Some((name, PathBuf::from(path)))
            })
            .collect())
    }

    fn claude_plugin_installed(&self, claude: &Path, id: &str) -> Result<bool> {
        let out = self.run(claude, &["plugin", "list", "--json"])?;
        let list: Vec<Value> = serde_json::from_str(out.trim())
            .map_err(|e| format!("reading `claude plugin list --json`: {e}"))?;
        Ok(list.iter().any(|p| {
            p.get("id").and_then(Value::as_str) == Some(id)
                && matches!(
                    p.get("scope").and_then(Value::as_str),
                    None | Some("") | Some("user")
                )
        }))
    }

    // ---- Antigravity --------------------------------------------------------

    fn antigravity_dir(&self, name: &str) -> PathBuf {
        self.home.join(".gemini/config/plugins").join(name)
    }

    fn install_antigravity(&self) -> Result<(Outcome, String)> {
        if (self.look_path)("agy").is_none() && !is_dir(&self.home.join(".gemini")) {
            return Ok((
                Outcome::Skipped,
                "agy is not on PATH and ~/.gemini does not exist".into(),
            ));
        }
        let dir = self.antigravity_dir(NAME);
        // Before anything is changed, the earlier name's cleanup included.
        check_antigravity_owned(&dir, NAME)?;
        let migrated = self.migrate_antigravity();
        // An earlier version wrote the server under NAME, which Antigravity
        // cannot use (see ANTIGRAVITY_SERVER): this takes the folder in place
        // (ownership checked above), so the old key is not left beside the new.
        let mcp = self.antigravity_mcp_config()?;
        replace_dir(&dir, |tmp| {
            write_file(
                &tmp.join("plugin.json"),
                self.plugin.read("plugin.json")?.as_bytes(),
            )?;
            write_file(&tmp.join("mcp_config.json"), &mcp)?;
            write_file(&tmp.join(SKILL_MARKER), SKILL_MARKER_NOTE.as_bytes())?;
            self.write_skills(&tmp.join("skills"))
        })?;
        let mut detail = format!("plugin folder {}", dir.display());
        if let Some(n) = migrated {
            detail.push_str(&format!("; {n}"));
        }
        Ok((Outcome::Installed, detail))
    }

    fn uninstall_antigravity_as(&self, name: &str) -> Result<(Outcome, String)> {
        let dir = self.antigravity_dir(name);
        if std::fs::symlink_metadata(&dir).is_err() {
            return Ok((Outcome::Skipped, "not installed".into()));
        }
        check_antigravity_owned(&dir, name)?;
        remove_all(&dir)?;
        Ok((Outcome::Removed, format!("deleted {}", dir.display())))
    }

    // ---- Gemini CLI (cleanup only) -------------------------------------------
    //
    // Google deprecated Gemini CLI, so it is no longer a target: nothing is
    // installed into it. What an earlier vrelay installed there is removed
    // (`gemini_cleanup`), and only that.

    /// The extension as an earlier vrelay wrote it, which `gemini extensions
    /// install` copied from.
    fn gemini_source(&self) -> PathBuf {
        self.agents_dir().join("gemini")
    }

    /// Where Gemini CLI keeps the installed extension.
    fn gemini_dir(&self, name: &str) -> PathBuf {
        self.home.join(".gemini/extensions").join(name)
    }

    /// Removes the Gemini CLI extension an earlier vrelay installed, under
    /// both names, and says what it did: `None` when there was none. One that
    /// vrelay did not install is left alone and reported (as skipped, never as
    /// a failure: nothing here is a target any more).
    pub fn gemini_cleanup(&self) -> Option<Report> {
        if self.validate().is_err() {
            return None;
        }
        let (mut removed, mut left) = (Vec::new(), Vec::new());
        for name in [LEGACY_NAME, NAME] {
            match self.uninstall_gemini_as(name) {
                Ok((Outcome::Removed, d)) => removed.push(d),
                Ok(_) => {}
                Err(e) => left.push(e),
            }
        }
        let (outcome, mut parts) = if removed.is_empty() {
            (Outcome::Skipped, Vec::new())
        } else {
            (
                Outcome::Removed,
                vec![format!(
                    "removed what an earlier vrelay installed ({}); Gemini CLI is no longer supported",
                    removed.join(", ")
                )],
            )
        };
        parts.extend(left);
        (!parts.is_empty()).then(|| Report {
            agent: Agent::Gemini,
            outcome,
            detail: parts.join("; "),
        })
    }

    fn uninstall_gemini_as(&self, name: &str) -> Result<(Outcome, String)> {
        let source = self.gemini_source();
        let installed = self.gemini_dir(name);
        let had_source = name == NAME && std::fs::symlink_metadata(&source).is_ok();
        let has_extension = std::fs::symlink_metadata(&installed).is_ok();
        let mut done = Vec::new();
        if has_extension {
            // Refuses an extension of this name that is not ours.
            check_gemini_owned(&installed, &source, name)?;
            match (self.look_path)("gemini") {
                Some(gemini) => {
                    self.run(&gemini, &["extensions", "uninstall", name])?;
                    done.push(format!("extension {name}"));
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
            remove_all(&source)?;
            let _ = std::fs::remove_dir(self.agents_dir());
            done.push(format!("deleted {}", source.display()));
        }
        if done.is_empty() {
            let why = if (self.look_path)("gemini").is_none() {
                "gemini is not on PATH"
            } else {
                "not installed"
            };
            return Ok((Outcome::Skipped, why.into()));
        }
        Ok((Outcome::Removed, done.join(", ")))
    }

    // ---- Codex --------------------------------------------------------------
    //
    // Codex has its own plugins (`codex plugin`): a marketplace folder with
    // `.agents/plugins/marketplace.json`, and a plugin in it with
    // `.codex-plugin/plugin.json`, `.mcp.json` and `skills/`. That carries the
    // skills and the MCP server in one step, is removed by one command, and
    // never edits `~/.codex/config.toml` by hand, so it is used instead of
    // `codex mcp add` plus copying skills. Checked against codex-cli 0.173.0
    // in a scratch CODEX_HOME.

    /// A one-plugin marketplace that Codex reads in place.
    fn codex_dir(&self) -> PathBuf {
        self.agents_dir().join("codex")
    }

    fn install_codex(&self) -> Result<(Outcome, String)> {
        let Some(codex) = (self.look_path)("codex") else {
            return Ok((Outcome::Skipped, "codex is not on PATH".into()));
        };
        let dir = self.codex_dir();
        // Before anything is written or removed (see `install_claude`).
        let markets = self.codex_marketplaces(&codex)?;
        if let Some((_, where_)) = markets.iter().find(|(n, _)| n == NAME) {
            if !same_path(where_, &dir) {
                return Err(format!(
                    "a Codex marketplace named {NAME} is registered from {}, not by vrelay \
                     agents install, so it was left alone: remove it with `codex plugin \
                     marketplace remove {NAME}` and run this again",
                    where_.display()
                ));
            }
        }
        let migrated = self.migrate_codex();
        replace_dir(&dir, |tmp| self.write_codex_marketplace(tmp))?;
        let id = format!("{NAME}@{NAME}");
        let mut detail = format!("plugin {id}, read from {}", dir.display());
        if !markets.iter().any(|(n, _)| n == NAME) {
            self.run(&codex, &["plugin", "marketplace", "add", utf8(&dir)?])?;
        }
        // The install and the update in one: it takes the folder as it is now
        // (a new version is a new cached copy) and is harmless twice.
        self.run(&codex, &["plugin", "add", &id])?;
        if let Some(n) = migrated {
            detail.push_str(&format!("; {n}"));
        }
        Ok((Outcome::Installed, detail))
    }

    fn uninstall_codex_as(&self, name: &str) -> Result<(Outcome, String)> {
        let dir = self.codex_dir();
        // The folder is the one the current name uses too: only that name's
        // uninstall clears it, the earlier name's only clears its registration.
        let had_dir = name == NAME && std::fs::symlink_metadata(&dir).is_ok();
        let Some(codex) = (self.look_path)("codex") else {
            if !had_dir {
                return Ok((Outcome::Skipped, "codex is not on PATH".into()));
            }
            remove_all(&dir)?;
            let _ = std::fs::remove_dir(self.agents_dir());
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
        let ours = markets.iter().find(|(n, _)| n == name).map(|(_, p)| p);
        if let Some(where_) = ours {
            if !same_path(where_, &dir) {
                if name == NAME {
                    remove_all(&dir)?;
                }
                let _ = std::fs::remove_dir(self.agents_dir());
                return Ok((
                    Outcome::Skipped,
                    format!(
                        "registered from {}, not by vrelay agents install, so it was left alone \
                         (remove it with `codex plugin marketplace remove {name}`)",
                        where_.display()
                    ),
                ));
            }
        }
        let id = format!("{name}@{name}");
        // As for Claude Code: only with the marketplace vrelay registered.
        let mine = ours.is_some();
        if mine && self.codex_plugin_installed(&codex, &id)? {
            self.run(&codex, &["plugin", "remove", &id])?;
            did = true;
        }
        if ours.is_some() {
            self.run(&codex, &["plugin", "marketplace", "remove", name])?;
            did = true;
        }
        if name == NAME {
            remove_all(&dir)?;
        }
        let _ = std::fs::remove_dir(self.agents_dir());
        if !did {
            return Ok((Outcome::Skipped, "not installed".into()));
        }
        Ok((Outcome::Removed, format!("plugin and marketplace {name}")))
    }

    /// Lays out a marketplace whose one plugin is `plugins/<name>`, with an
    /// `.mcp.json` that runs this vrelay.
    fn write_codex_marketplace(&self, dir: &Path) -> Result<()> {
        let market = json!({
            "name": NAME,
            "plugins": [{
                "name": NAME,
                "source": {"source": "local", "path": format!("./plugins/{NAME}")},
                "policy": {"installation": "AVAILABLE", "authentication": "ON_INSTALL"},
                "category": "Productivity",
            }],
        });
        write_file(
            &dir.join(".agents/plugins/marketplace.json"),
            &marshal(&market)?,
        )?;
        let plugin = dir.join("plugins").join(NAME);
        write_file(
            &plugin.join(".codex-plugin/plugin.json"),
            self.plugin.read(".codex-plugin/plugin.json")?.as_bytes(),
        )?;
        write_file(&plugin.join(".mcp.json"), &self.mcp_config()?)?;
        self.write_skills(&plugin.join("skills"))
    }

    /// Each registered marketplace's name and folder (`codex plugin
    /// marketplace list` prints a table, or a sentence for none).
    fn codex_marketplaces(&self, codex: &Path) -> Result<Vec<(String, PathBuf)>> {
        let out = self.run(codex, &["plugin", "marketplace", "list"])?;
        let mut lines = out.lines().map(str::trim).filter(|l| !l.is_empty());
        let Some(first) = lines.next() else {
            return Ok(Vec::new());
        };
        if first.starts_with("No plugin marketplaces") {
            return Ok(Vec::new());
        }
        if !first.starts_with("MARKETPLACE") {
            return Err(format!(
                "reading `codex plugin marketplace list`: did not expect {first:?}"
            ));
        }
        Ok(lines
            .filter_map(|l| {
                let (name, root) = l.split_once(char::is_whitespace)?;
                Some((name.to_string(), PathBuf::from(root.trim())))
            })
            .collect())
    }

    fn codex_plugin_installed(&self, codex: &Path, id: &str) -> Result<bool> {
        let out = self.run(codex, &["plugin", "list", "--json"])?;
        let v: Value = serde_json::from_str(out.trim())
            .map_err(|e| format!("reading `codex plugin list --json`: {e}"))?;
        Ok(v["installed"]
            .as_array()
            .is_some_and(|l| l.iter().any(|p| p["pluginId"] == id)))
    }

    // ---- Claude Desktop -----------------------------------------------------
    //
    // Claude Desktop has no command to add an MCP server, so its config file
    // gets one `mcpServers` entry, written into the text of the file so that
    // every other byte stays as it was. This is the way that keeps itself
    // current: the entry runs the installed vrelay by its full path, and an
    // update replaces that file. (The `.mcpb` extension is the other way; it
    // is a release asset, not something this installs.)

    fn desktop_dir(&self) -> PathBuf {
        self.home.join("Library/Application Support/Claude")
    }

    fn desktop_config(&self) -> PathBuf {
        self.desktop_dir().join("claude_desktop_config.json")
    }

    /// Whether `v` is an entry this installer would write: `command` is a
    /// vrelay, `args` is `["mcp"]`, and nothing else is in it. An entry with
    /// anything else (another program, an `env`) is someone's own.
    fn desktop_entry_is_ours(v: &Value) -> bool {
        let Some(o) = v.as_object() else { return false };
        o.len() == 2
            && o.get("args") == Some(&json!(["mcp"]))
            && o.get("command").and_then(Value::as_str).is_some_and(|c| {
                let p = Path::new(c);
                p.is_absolute() && p.file_name().is_some_and(|n| n == "vrelay")
            })
    }

    /// The config file's text and where to write it (a link is followed: it
    /// is edited where it points).
    fn read_desktop_config(&self) -> Result<Option<(PathBuf, String)>> {
        let file = self.desktop_config();
        if std::fs::symlink_metadata(&file).is_err() {
            return Ok(None);
        }
        let target = std::fs::canonicalize(&file).map_err(|e| io_err("read", &file, e))?;
        let text = std::fs::read_to_string(&target).map_err(|e| io_err("read", &target, e))?;
        Ok(Some((target, text)))
    }

    fn install_claude_desktop(&self) -> Result<(Outcome, String)> {
        if !is_dir(&self.desktop_dir()) {
            return Ok((
                Outcome::Skipped,
                "Claude Desktop has not been run (no ~/Library/Application Support/Claude)".into(),
            ));
        }
        let migrated = self.migrate_claude_desktop();
        let entry = self.server()?;
        let file = self.desktop_config();
        let (target, text) = match self.read_desktop_config()? {
            Some(x) => x,
            None => (file.clone(), String::new()),
        };
        let path = ["mcpServers", NAME];
        if !text.trim().is_empty() {
            let broken = |e: String| {
                format!(
                    "{} is not JSON vrelay can edit ({e}), so it was left alone",
                    file.display()
                )
            };
            if jsonc::has_member(&text, &path).map_err(broken)? {
                let ours = jsonc::member_value(&text, &path)
                    .map_err(broken)?
                    .is_some_and(|v| Self::desktop_entry_is_ours(&v));
                if !ours {
                    return Err(format!(
                        "{} already has an mcpServers entry named {NAME:?} that vrelay did not \
                         write, so it was left alone: remove it (or rename it) and run this again",
                        file.display()
                    ));
                }
            }
        }
        let (new, put) = jsonc::put_member(&text, &["mcpServers"], NAME, &entry).map_err(|e| {
            format!(
                "could not edit {} ({e}): add the {NAME:?} entry by hand",
                file.display()
            )
        })?;
        if put == jsonc::Put::Unchanged {
            let mut detail = format!("mcpServers.{NAME} in {} is already set", file.display());
            if let Some(n) = migrated {
                detail.push_str(&format!("; {n}"));
            }
            return Ok((Outcome::Installed, detail));
        }
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(&target)
                .map(|m| m.permissions().mode() & 0o777)
                .unwrap_or(0o644)
        };
        write_file_mode(&target, new.as_bytes(), mode)?;
        let what = match put {
            jsonc::Put::Replaced => "updated",
            _ => "added",
        };
        let mut detail = format!(
            "{what} mcpServers.{NAME} in {} (restart Claude Desktop to use it)",
            file.display()
        );
        if let Some(n) = migrated {
            detail.push_str(&format!("; {n}"));
        }
        Ok((Outcome::Installed, detail))
    }

    fn uninstall_claude_desktop_as(&self, name: &str) -> Result<(Outcome, String)> {
        let file = self.desktop_config();
        let Some((target, text)) = self.read_desktop_config()? else {
            return Ok((Outcome::Skipped, "not installed".into()));
        };
        let path = ["mcpServers", name];
        let broken = |e: String| {
            format!(
                "{} is not JSON vrelay can edit ({e}), so it was left alone",
                file.display()
            )
        };
        if !jsonc::has_member(&text, &path).map_err(broken)? {
            return Ok((Outcome::Skipped, "not installed".into()));
        }
        let ours = jsonc::member_value(&text, &path)
            .map_err(broken)?
            .is_some_and(|v| Self::desktop_entry_is_ours(&v));
        if !ours {
            return Ok((
                Outcome::Skipped,
                format!(
                    "the mcpServers entry named {name:?} in {} was not written by vrelay, so it \
                     was left alone",
                    file.display()
                ),
            ));
        }
        let (new, _) = jsonc::remove_member(&text, &path).map_err(|e| {
            format!(
                "could not edit {} ({e}): remove the {name:?} entry under \"mcpServers\" by hand",
                file.display()
            )
        })?;
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(&target)
                .map_err(|e| io_err("read", &target, e))?
                .permissions()
                .mode()
                & 0o777
        };
        write_file_mode(&target, new.as_bytes(), mode)?;
        Ok((
            Outcome::Removed,
            format!("mcpServers.{name} in {}", file.display()),
        ))
    }

    // ---- OpenCode -----------------------------------------------------------

    fn opencode_dir(&self) -> PathBuf {
        match &self.config_home {
            Some(c) => c.join("opencode"),
            None => self.home.join(".config/opencode"),
        }
    }

    fn opencode_skills_dir(&self) -> PathBuf {
        self.opencode_dir().join("skills")
    }

    fn install_opencode(&self) -> Result<(Outcome, String)> {
        let Some(opencode) = (self.look_path)("opencode") else {
            return Ok((Outcome::Skipped, "opencode is not on PATH".into()));
        };
        // A config vrelay cannot read is a reason to leave OpenCode alone, and
        // only OpenCode: the other agents are installed as usual.
        if let Some(why) = self.opencode_unreadable("install")? {
            return Ok((Outcome::Skipped, why));
        }
        let command = self.command_str()?;
        let skills = self.plugin.skill_names()?;
        let root = self.opencode_skills_dir();
        // Check every folder, and the config's entry of this name, before
        // changing anything: `opencode mcp add` would overwrite an entry that
        // is someone's own.
        for s in &skills {
            check_skill_owned(&root.join(s))?;
        }
        if let Some((file, entry)) = self.opencode_server(NAME)? {
            if !opencode_entry_is_ours(&entry) {
                return Err(format!(
                    "{} already has an MCP server entry named {NAME:?} that vrelay did not \
                     write, so it was left alone: remove it (or rename it) and run this again",
                    file.display()
                ));
            }
        }
        // The entry an earlier version wrote under its old name goes first.
        let migrated = match self.remove_opencode_server(LEGACY_NAME) {
            Ok((Some(f), _)) => Some(format!(
                "removed the earlier {LEGACY_NAME} MCP server from {}",
                f.display()
            )),
            Ok((None, _)) => None,
            Err(e) => Some(format!("could not remove the earlier {LEGACY_NAME}: {e}")),
        };
        // OpenCode's own command edits its config and keeps the comments in it.
        self.run(
            &opencode,
            &["mcp", "add", "--global", NAME, "--", command, "mcp"],
        )?;
        for s in &skills {
            // Built whole, marker included, then swapped in: a failure part
            // way never leaves a folder a later run would not recognise.
            replace_dir(&root.join(s), |tmp| {
                for (rel, text) in self.plugin.under(&format!("skills/{s}")) {
                    write_file(&tmp.join(rel), text.as_bytes())?;
                }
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
            detail.push_str(&format!("; removed old skills {}", stale.join(", ")));
        }
        if let Some(n) = migrated {
            detail.push_str(&format!("; {n}"));
        }
        Ok((Outcome::Installed, detail))
    }

    fn uninstall_opencode(&self) -> Result<(Outcome, String)> {
        // Unlike an install, this is a failure: vrelay's own entry may be in
        // that file, pointing at a binary that is about to go, and the command
        // has to say so in its exit status as well as in words.
        if let Some(why) = self.opencode_unreadable("uninstall")? {
            return Ok((Outcome::Failed, why));
        }
        let skills = self.plugin.skill_names()?;
        let root = self.opencode_skills_dir();
        // Check every folder before changing anything, the config included.
        let mut remove: Vec<String> = Vec::new();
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
        let mut done: Vec<String> = Vec::new();
        for s in &remove {
            remove_all(&root.join(s))?;
            done.push(format!("skill {s}"));
        }
        // Only an entry vrelay wrote: an entry of this name that is someone's
        // own stays, and is said so.
        let mut kept: Vec<String> = Vec::new();
        match self.remove_opencode_server(NAME)? {
            (Some(file), _) => done.insert(0, format!("MCP server in {}", file.display())),
            (None, Some(file)) => kept.push(format!(
                "the MCP server entry named {NAME:?} in {} was not written by vrelay, so it was \
                 left alone",
                file.display()
            )),
            (None, None) => {}
        }
        // And the one an earlier version wrote under its old name.
        match self.remove_opencode_server(LEGACY_NAME) {
            Ok((Some(file), _)) => done.insert(
                0,
                format!("the earlier {LEGACY_NAME} MCP server in {}", file.display()),
            ),
            Ok(_) => {}
            Err(e) => done.push(format!("could not remove the earlier {LEGACY_NAME}: {e}")),
        }
        if done.is_empty() {
            return Ok((
                Outcome::Skipped,
                if kept.is_empty() {
                    "not installed".into()
                } else {
                    kept.join("; ")
                },
            ));
        }
        done.extend(kept);
        Ok((Outcome::Removed, done.join(", ")))
    }

    /// Says which OpenCode config file vrelay cannot read, and what to do about
    /// it, or `None` when every one reads (a blank file does). OpenCode accepts
    /// more than vrelay's reader (JSON5), so a config that works for OpenCode can
    /// still be one vrelay will not edit blind.
    fn opencode_unreadable(&self, again: &str) -> Result<Option<String>> {
        for (file, _, text) in self.opencode_configs()? {
            if text.trim().is_empty() {
                continue;
            }
            if let Err(e) = jsonc::check(&text) {
                return Ok(Some(format!(
                    "{} could not be read ({e}), so vrelay left OpenCode alone and changed \
                     nothing for it. vrelay reads JSON with comments and trailing commas; \
                     JSON5 (unquoted keys, single quotes) is the usual cause. Fix that file, \
                     then run `vrelay agents {again}` again",
                    file.display()
                )));
            }
        }
        Ok(None)
    }

    /// OpenCode's global config file(s) that exist, with each one's text read
    /// where it points (a link, into a dotfiles repository say, is followed).
    fn opencode_configs(&self) -> Result<Vec<(PathBuf, PathBuf, String)>> {
        let mut out = Vec::new();
        for fname in ["opencode.jsonc", "opencode.json"] {
            let file = self.opencode_dir().join(fname);
            if std::fs::symlink_metadata(&file).is_err() {
                continue;
            }
            let target =
                std::fs::canonicalize(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let text = std::fs::read_to_string(&target)
                .map_err(|e| format!("read {}: {e}", target.display()))?;
            out.push((file, target, text));
        }
        Ok(out)
    }

    /// The MCP server entry named `name` in OpenCode's global config (under
    /// `mcp` or `mcp.servers`), and the file it is in. Comments and trailing
    /// commas in the file are read past. An entry that is there but whose value
    /// still cannot be read as JSON, or a config that cannot be parsed at all
    /// (whether or not it mentions the name: a key can be spelled with escapes),
    /// is returned as `null`: present and not vrelay's, never taken for absent.
    /// (A blank file holds nothing.)
    fn opencode_server(&self, name: &str) -> Result<Option<(PathBuf, Value)>> {
        for (file, _, text) in self.opencode_configs()? {
            for at in [&["mcp", "servers", name][..], &["mcp", name][..]] {
                match jsonc::member_value(&text, at) {
                    Ok(Some(v)) => return Ok(Some((file, v))),
                    Ok(None) => {
                        if jsonc::has_member(&text, at) == Ok(true) {
                            return Ok(Some((file, Value::Null)));
                        }
                    }
                    Err(_) if text.trim().is_empty() => {}
                    Err(_) => return Ok(Some((file, Value::Null))),
                }
            }
        }
        Ok(None)
    }

    /// Deletes the server entry named `name` from OpenCode's global config,
    /// keeping the rest of the file, comments included, as it was. A config
    /// that is a link is edited where it points.
    ///
    /// Only an entry shaped like the one this installer writes
    /// ([`opencode_entry_is_ours`]) is removed. Returns the file it was removed
    /// from, and (when nothing was removed) the file holding an entry of that
    /// name that is not vrelay's, which is left as it is.
    fn remove_opencode_server(&self, name: &str) -> Result<(Option<PathBuf>, Option<PathBuf>)> {
        let mut foreign = None;
        for (file, target, mut text) in self.opencode_configs()? {
            let mut removed_any = false;
            for at in [&["mcp", "servers", name][..], &["mcp", name][..]] {
                match jsonc::member_value(&text, at) {
                    Ok(Some(v)) if opencode_entry_is_ours(&v) => {}
                    Ok(Some(_)) => {
                        foreign.get_or_insert_with(|| file.clone());
                        continue;
                    }
                    // There but not readable as JSON: present, and not ours.
                    Ok(None) if jsonc::has_member(&text, at) == Ok(true) => {
                        foreign.get_or_insert_with(|| file.clone());
                        continue;
                    }
                    Ok(None) => continue,
                    // The earlier name is looked for quietly; for this one,
                    // a config that cannot be read is said, so it is not
                    // taken for "not installed".
                    Err(_) if name == LEGACY_NAME => continue,
                    Err(e) => {
                        return Err(format!(
                        "could not edit {} ({e}): remove the {name:?} entry under \"mcp\" by hand",
                        file.display()
                    ))
                    }
                }
                let (out, removed) = jsonc::remove_member(&text, at).map_err(|e| {
                    format!(
                        "could not edit {} ({e}): remove the {name:?} entry under \"mcp\" by hand",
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
            let mode = {
                use std::os::unix::fs::PermissionsExt;
                std::fs::metadata(&target)
                    .map_err(|e| format!("{}: {e}", target.display()))?
                    .permissions()
                    .mode()
                    & 0o777
            };
            write_file_mode(&target, text.as_bytes(), mode)?;
            return Ok((Some(file), None));
        }
        Ok((None, foreign))
    }
}

/// Whether an OpenCode MCP entry is the one this installer writes: a local
/// server whose `command` is exactly `[<path ending /vrelay>, "mcp"]`.
fn opencode_entry_is_ours(v: &Value) -> bool {
    let Some(cmd) = v.get("command").and_then(Value::as_array) else {
        return false;
    };
    cmd.len() == 2
        && cmd[1] == "mcp"
        && cmd[0].as_str().is_some_and(|c| {
            let p = Path::new(c);
            p.is_absolute() && p.file_name().is_some_and(|n| n == "vrelay")
        })
}

/// Whether an Antigravity `mcp_config.json` is the one this installer writes:
/// one server, keyed `name` (what an earlier version wrote) or
/// [`ANTIGRAVITY_SERVER`] (what this one writes), running `[<an absolute path ending /vrelay>] mcp` and
/// nothing else in it.
fn antigravity_config_is_ours(text: &str, name: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    let Some(top) = v.as_object() else {
        return false;
    };
    let Some(servers) = top.get("mcpServers").and_then(Value::as_object) else {
        return false;
    };
    top.len() == 1
        && servers.len() == 1
        && servers
            .get(ANTIGRAVITY_SERVER)
            .or_else(|| servers.get(name))
            .is_some_and(|e| {
                e.as_object().is_some_and(|o| o.len() == 2)
                    && e.get("args") == Some(&json!(["mcp"]))
                    && e.get("command").and_then(Value::as_str).is_some_and(|c| {
                        let p = Path::new(c);
                        p.is_absolute() && p.file_name().is_some_and(|n| n == "vrelay")
                    })
            })
}

/// Refuses a plugin folder that vrelay did not write, and a link: install
/// never writes one, so it is someone's own setup, such as a link into a
/// checkout. A folder is vrelay's when its manifest names this plugin *and* it
/// carries the marker install leaves, or (what an earlier version wrote, with
/// no marker) its `mcp_config.json` is exactly the server entry install writes:
/// a folder that only borrows the name is not.
fn check_antigravity_owned(dir: &Path, name: &str) -> Result<()> {
    let Ok(info) = std::fs::symlink_metadata(dir) else {
        return Ok(());
    };
    if info.file_type().is_symlink() {
        return Err(format!(
            "{} is a link, not a folder vrelay wrote, so it was left alone: remove the link and run this again",
            dir.display()
        ));
    }
    let named = std::fs::read_to_string(dir.join("plugin.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("name").and_then(Value::as_str).map(str::to_string));
    let written_by_us = has_marker(dir)
        || std::fs::read_to_string(dir.join("mcp_config.json"))
            .is_ok_and(|t| antigravity_config_is_ours(&t, name));
    if named.as_deref() == Some(name) && written_by_us {
        return Ok(());
    }
    Err(format!(
        "{} exists but is not a plugin vrelay wrote, so it was left alone: move it away and run this again",
        dir.display()
    ))
}

/// Refuses an extension folder Gemini CLI holds under this name that vrelay
/// did not install: one that is a link, or that was not installed from
/// vrelay's own source folder.
fn check_gemini_owned(installed: &Path, source: &Path, name: &str) -> Result<()> {
    let Ok(info) = std::fs::symlink_metadata(installed) else {
        return Ok(());
    };
    if info.file_type().is_symlink() {
        return Err(format!(
            "{} is a link (a `gemini extensions link`), not an extension vrelay installed, so it was left alone: \
             run `gemini extensions uninstall {name}` and run this again",
            installed.display()
        ));
    }
    let meta = std::fs::read_to_string(installed.join(".gemini-extension-install.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let ours = meta.as_ref().is_some_and(|m| {
        m.get("type").and_then(Value::as_str) == Some("local")
            && m.get("source")
                .and_then(Value::as_str)
                .is_some_and(|s| same_path(Path::new(s), source))
    });
    if ours {
        return Ok(());
    }
    Err(format!(
        "the Gemini CLI extension {name} ({}) was not installed by vrelay, so it was left alone: \
         run `gemini extensions uninstall {name}` and run this again",
        installed.display()
    ))
}

/// What installing or uninstalling for Gemini CLI itself says.
const GEMINI_GONE: &str = "Gemini CLI is no longer supported";

/// Left in each skill folder install writes, so a later install or uninstall
/// knows the folder is this plugin's.
const SKILL_MARKER: &str = ".vitruvian-desktop-relay-mcp";

/// What an earlier version left in its skill folders.
const LEGACY_SKILL_MARKER: &str = ".vitruvian-relay";

const SKILL_MARKER_NOTE: &str =
    "Written by `vrelay agents install`; `vrelay agents uninstall` removes this folder.\n";

/// Whether a skill folder carries this plugin's marker, or the one an earlier
/// version of it left.
fn has_marker(dir: &Path) -> bool {
    dir.join(SKILL_MARKER).exists() || dir.join(LEGACY_SKILL_MARKER).exists()
}

/// Refuses a skill folder that is not this plugin's: one with no marker,
/// unless it is a link to the same skill inside a copy of this plugin (a hand
/// install): `.../vitruvian-relay/skills/<name>` (an installed plugin folder)
/// or `.../connector/plugin/skills/<name>` (a repository checkout).
fn check_skill_owned(dir: &Path) -> Result<()> {
    let Ok(info) = std::fs::symlink_metadata(dir) else {
        return Ok(());
    };
    let ours = if info.file_type().is_symlink() {
        std::fs::read_link(dir).is_ok_and(|t| {
            links_to_our_skill(&t, &dir.file_name().unwrap_or_default().to_string_lossy())
        })
    } else {
        has_marker(dir)
    };
    if ours {
        return Ok(());
    }
    Err(format!(
        "{} exists but is not this plugin's skill, so it was left alone: move it away and run this again",
        dir.display()
    ))
}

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
    parts[n - 3] == NAME
        || parts[n - 3] == LEGACY_NAME
        || (n >= 4 && parts[n - 3] == "plugin" && parts[n - 4] == "connector")
}

/// Skill folders carrying this plugin's marker whose names are not in
/// `current`: skills an earlier version shipped.
fn stale_skills(root: &Path, current: &[String]) -> Result<Vec<String>> {
    let entries = match std::fs::read_dir(root) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("read {}: {e}", root.display())),
    };
    let mut stale = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        // `file_type` does not follow links: a link is never stale.
        let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
        if current.contains(&name) || !is_dir {
            continue;
        }
        if has_marker(&e.path()) {
            stale.push(name);
        }
    }
    stale.sort();
    Ok(stale)
}

// ---- files ------------------------------------------------------------------

fn utf8(p: &Path) -> Result<&str> {
    p.to_str()
        .ok_or_else(|| format!("{} is not UTF-8", p.display()))
}

fn io_err(what: &str, p: &Path, e: std::io::Error) -> String {
    format!("{what} {}: {e}", p.display())
}

/// Removes a file, link or folder (a link itself, never what it points at).
fn remove_all(p: &Path) -> Result<()> {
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

struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Builds the new folder beside the old one and swaps it in, so an agent
/// never reads a half-written plugin.
fn replace_dir(dir: &Path, build: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let parent = dir.parent().ok_or("a folder with no parent")?;
    std::fs::create_dir_all(parent).map_err(|e| io_err("create", parent, e))?;
    let base = dir.file_name().unwrap_or_default().to_string_lossy();
    let mut n = 0;
    let tmp = loop {
        let candidate = parent.join(format!(
            ".{base}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        match std::fs::create_dir(&candidate) {
            Ok(()) => break candidate,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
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

fn write_file(name: &Path, data: &[u8]) -> Result<()> {
    write_file_mode(name, data, 0o644)
}

/// Creates a new file `path` (it must not exist, and a link there is never
/// followed) that has `mode` from the start, so nothing is ever in it that
/// another user could read through a wider mode.
pub(crate) fn create_with_mode(path: &Path, mode: u32) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let f = std::fs::OpenOptions::new()
        .write(true)
        // O_CREAT | O_EXCL: fails if anything is there, a link included.
        .create_new(true)
        .mode(mode)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    // The umask can only have narrowed what it was created with; make it exact
    // before any data goes in.
    f.set_permissions(std::fs::Permissions::from_mode(mode))?;
    Ok(f)
}

/// Writes `data` to `name` with `mode`, atomically: into a new temporary file
/// in the same folder that has `mode` from the start, then renamed over `name`,
/// so a crash never leaves a truncated file and the file is never wider than
/// `mode`. A link at `name` is refused, not followed: a caller that means to
/// edit where a link points resolves it first (as OpenCode's and Claude
/// Desktop's configs are) and passes the target.
pub(crate) fn write_file_mode(name: &Path, data: &[u8], mode: u32) -> Result<()> {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let parent = name.parent().ok_or("a file with no folder")?;
    std::fs::create_dir_all(parent).map_err(|e| io_err("create", parent, e))?;
    if std::fs::symlink_metadata(name).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!(
            "{} is a symbolic link; vrelay does not write through one",
            name.display()
        ));
    }
    let base = name.file_name().unwrap_or_default().to_string_lossy();
    let mut attempt = 0;
    let (tmp, mut f) = loop {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let tmp = parent.join(format!(
            ".{base}-{}-{}-{nanos}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        match create_with_mode(&tmp, mode) {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempt < 100 => {
                attempt += 1
            }
            Err(e) => return Err(io_err("write", name, e)),
        }
    };
    let mut write = || -> std::io::Result<()> {
        f.write_all(data)?;
        f.sync_all()?;
        std::fs::rename(&tmp, name)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        io_err("write", name, e)
    })
}

fn marshal(v: &Value) -> Result<Vec<u8>> {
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

// ---- the command ------------------------------------------------------------

/// Picks the vrelay the agents will run: the one given, or the one running
/// now. A copy inside a build folder or a temporary folder would vanish, so it
/// is refused, named on purpose or not.
pub fn install_command(
    explicit: Option<&str>,
    executable: &dyn Fn() -> std::io::Result<PathBuf>,
    temp_roots: &[PathBuf],
) -> Result<PathBuf> {
    let p = match explicit {
        Some(p) => PathBuf::from(p),
        None => {
            executable().map_err(|e| format!("finding this program: {e} (pass --command PATH)"))?
        }
    };
    let abs = std::path::absolute(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let info = std::fs::metadata(&abs).map_err(|e| format!("{}: {e}", abs.display()))?;
    {
        use std::os::unix::fs::PermissionsExt;
        if info.is_dir() || info.permissions().mode() & 0o111 == 0 {
            return Err(format!("{} is not an executable file", abs.display()));
        }
    }
    if looks_temporary(&abs, temp_roots) {
        return Err(if explicit.is_some() {
            format!(
                "{} is in a build or temporary folder, which agents cannot rely on (it \
                 disappears with a clean or a reboot): pass the installed vrelay, \
                 `~/.local/share/vrelay/vrelay`",
                abs.display()
            )
        } else {
            format!(
                "this vrelay is running from a build or temporary folder ({}), which agents \
                 cannot rely on: install vrelay (`install --from`, or the install target) and \
                 run `~/.local/share/vrelay/vrelay agents install`",
                abs.display()
            )
        });
    }
    Ok(abs)
}

/// The folders that are cleared on reboot or by a sweep, on this machine.
pub fn system_temp_roots() -> Vec<PathBuf> {
    let mut roots = vec![std::env::temp_dir()];
    for t in [
        "/tmp",
        "/private/tmp",
        "/var/folders",
        "/private/var/folders",
    ] {
        roots.push(PathBuf::from(t));
    }
    roots
}

/// Reports a path inside a Bazel output tree (`bazel-bin`, `bazel-out`, an
/// `execroot`, a `.runfiles` folder, the output base `_bazel_<user>`), a
/// cargo `target/debug` or `target/release`, or a temporary folder.
pub fn looks_temporary(p: &Path, temp_roots: &[PathBuf]) -> bool {
    let mut candidates = vec![p.to_path_buf()];
    if let Ok(r) = std::fs::canonicalize(p) {
        candidates.push(r);
    }
    let mut tmps: Vec<PathBuf> = Vec::new();
    for t in temp_roots {
        tmps.push(t.clone());
        if let Ok(r) = std::fs::canonicalize(t) {
            tmps.push(r);
        }
    }
    for c in &candidates {
        let parts: Vec<String> = c
            .components()
            .filter_map(|x| match x {
                std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        for (i, elem) in parts.iter().enumerate() {
            if elem.starts_with("bazel-")
                || elem == "execroot"
                || elem.starts_with("_bazel_")
                || elem.ends_with(".runfiles")
                || (elem == "target"
                    && parts
                        .get(i + 1)
                        .is_some_and(|n| n == "debug" || n == "release"))
            {
                return true;
            }
        }
        if tmps.iter().any(|t| c.starts_with(t)) {
            return true;
        }
    }
    false
}

/// `XDG_CONFIG_HOME`, or `None` when it is unset or relative: the XDG spec
/// says to ignore a relative value.
pub fn xdg_config_home(value: Option<&str>) -> Option<PathBuf> {
    value
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && !p.as_os_str().is_empty())
}

/// Everything `vrelay agents` needs from outside: the real thing in
/// `run_cli`, stand-ins in tests.
pub struct Cli<'a> {
    pub home: PathBuf,
    pub config_home: Option<PathBuf>,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    /// This program's path (`std::env::current_exe`).
    pub executable: &'a dyn Fn() -> std::io::Result<PathBuf>,
    pub temp_roots: Vec<PathBuf>,
    pub run: &'a dyn Runner,
    pub look_path: &'a dyn Fn(&str) -> Option<PathBuf>,
    pub now: u64,
}

const USAGE: &str = "usage: vrelay agents <install|uninstall> [--agents claude-code,claude-desktop,codex,antigravity,opencode] [--command <path to vrelay>]";

impl Cli<'_> {
    /// `vrelay agents install|uninstall ...`. Prints one line per agent;
    /// fails if any agent failed (the others are still done).
    pub fn run(&self, args: &[String], out: &mut dyn Write) -> Result<()> {
        let (remove, rest) = match args.split_first() {
            Some((a, rest)) if a == "install" => (false, rest),
            Some((a, rest)) if a == "uninstall" => (true, rest),
            _ => return Err(USAGE.into()),
        };
        let mut only = "all".to_string();
        let mut command: Option<String> = None;
        let mut it = rest.iter();
        while let Some(a) = it.next() {
            let (flag, inline) = match a.split_once('=') {
                Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
                _ => (a.as_str(), None),
            };
            let mut value = || inline.clone().or_else(|| it.next().cloned()).ok_or(USAGE);
            match flag {
                "--agents" => only = value()?,
                "--command" if !remove => command = Some(value()?),
                _ => return Err(format!("{USAGE}\n(got {a:?})")),
            }
        }
        let list = parse_agents(&only)?;
        // With no list (every agent), Gemini CLI's leftover extension from an
        // earlier vrelay goes too; a named list touches only what it names.
        let every_agent = matches!(only.trim(), "" | "all");
        let plugin = Plugin::embedded();
        let mut installer = Installer {
            home: self.home.clone(),
            config_home: self.config_home.clone(),
            data_dir: self.data_dir.clone(),
            command: PathBuf::new(),
            plugin: &plugin,
            run: self.run,
            look_path: self.look_path,
        };
        installer.validate()?;
        let mut reports = if remove {
            installer.uninstall(&list)
        } else {
            installer.command =
                install_command(command.as_deref(), self.executable, &self.temp_roots)?;
            let _ = writeln!(
                out,
                "Setting up agents to run {} mcp\n",
                installer.command.display()
            );
            installer.install(&list)
        };
        if every_agent {
            reports.extend(installer.gemini_cleanup());
        }
        let result = report(out, &reports, remove);
        self.log(if remove { "uninstall" } else { "install" }, &reports);
        result
    }

    /// One line in `agents.log`, best effort: it is a record for the person,
    /// and the installer and the updater run this where nobody watches.
    fn log(&self, what: &str, reports: &[Report]) {
        let parts: Vec<String> = reports
            .iter()
            .map(|r| format!("{} {}", r.agent.id(), r.outcome.word()))
            .collect();
        let failures: Vec<String> = reports
            .iter()
            .filter(|r| r.outcome == Outcome::Failed)
            .map(|r| format!("{}: {}", r.agent.id(), r.detail))
            .collect();
        let mut line = format!("{what}: {}", parts.join(", "));
        if !failures.is_empty() {
            line.push_str(&format!(" [{}]", failures.join("; ")));
        }
        if let Err(e) = append_log(&self.log_dir, self.now, &line) {
            eprintln!("vrelay: {e}");
        }
    }
}

/// The log's name, in the log folder.
pub const LOG_NAME: &str = "agents.log";
const LOG_MAX_BYTES: u64 = 256 * 1024;

/// Adds one line to `agents.log` (mode 0600, in the log folder). Past 256 KiB
/// the old log moves to `agents.log.1` first.
pub fn append_log(log_dir: &Path, now: u64, text: &str) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    crate::state::ensure_private_dir(log_dir)?;
    let path = log_dir.join(LOG_NAME);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_MAX_BYTES) {
        let _ = std::fs::rename(&path, log_dir.join(format!("{LOG_NAME}.1")));
    }
    let one_line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    writeln!(f, "{} {one_line}", crate::control::utc(now))
        .map_err(|e| format!("write {}: {e}", path.display()))
}

pub(crate) fn report(out: &mut dyn Write, reports: &[Report], remove: bool) -> Result<()> {
    let (mut failed, mut changed) = (0, 0);
    for r in reports {
        let _ = writeln!(
            out,
            "  {:<12} {:<10} {}",
            r.agent.title(),
            r.outcome.word(),
            r.detail
        );
        match r.outcome {
            Outcome::Failed => failed += 1,
            Outcome::Installed | Outcome::Removed => changed += 1,
            Outcome::Skipped => {}
        }
    }
    if changed > 0 {
        let _ = writeln!(out, "\nRestart open agent sessions to pick up the change.");
        if !remove {
            let _ = writeln!(
                out,
                "Not signed in yet? Run `vrelay login`, then ask the agent for the vrelay status."
            );
        }
    }
    if failed > 0 {
        return Err(format!(
            "{failed} of {} agents failed; see above",
            reports.len()
        ));
    }
    Ok(())
}

/// `vrelay agents ...` on this Mac.
pub fn run_cli(cfg: &Config, args: &[String], out: &mut dyn Write) -> Result<()> {
    let home = cfg.home.clone();
    let config_home = xdg_config_home(std::env::var("XDG_CONFIG_HOME").ok().as_deref());
    let look = system_look_path(&home, std::env::var("PATH").ok().as_deref());
    let run = ExecRunner {
        home: home.clone(),
        config_home: config_home.clone(),
    };
    Cli {
        home,
        config_home,
        data_dir: cfg.dir.clone(),
        log_dir: cfg.log_dir.clone(),
        executable: &std::env::current_exe,
        temp_roots: system_temp_roots(),
        run: &run,
        look_path: &look,
        now: crate::state::now_unix(),
    }
    .run(args, out)
}
