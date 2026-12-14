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

//! pdctl's own folder: `~/.config/vitruvian/pagerduty-mcp` (or
//! `$PAGERDUTY_MCP_HOME`), private (0700), with `config.json` and
//! `credentials.json` (0600), the cache, the audit log and global runbooks.

use crate::util;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const US_MCP_ENDPOINT: &str = "https://mcp.pagerduty.com/mcp";
pub const EU_MCP_ENDPOINT: &str = "https://mcp.eu.pagerduty.com/mcp";
pub const US_API_BASE: &str = "https://api.pagerduty.com";
pub const EU_API_BASE: &str = "https://api.eu.pagerduty.com";
pub const DEFAULT_POLL_SECONDS: u64 = 30;
pub const SETUP_COMMAND: &str = "pdctl setup --token";

/// Where pdctl keeps its files.
#[derive(Debug, Clone)]
pub struct Paths {
    pub home: PathBuf,
}

impl Paths {
    /// `$PAGERDUTY_MCP_HOME`, else `~/.config/vitruvian/pagerduty-mcp`.
    pub fn resolve() -> Self {
        let home = std::env::var_os("PAGERDUTY_MCP_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                util::home_dir()
                    .join(".config")
                    .join("vitruvian")
                    .join("pagerduty-mcp")
            });
        Self { home }
    }

    pub fn at(home: impl Into<PathBuf>) -> Self {
        Self { home: home.into() }
    }

    pub fn config_file(&self) -> PathBuf {
        self.home.join("config.json")
    }
    pub fn credentials_file(&self) -> PathBuf {
        self.home.join("credentials.json")
    }
    pub fn credentials_lock(&self) -> PathBuf {
        self.home.join("credentials.lock")
    }
    pub fn cache_file(&self) -> PathBuf {
        self.home.join("cache.json")
    }
    pub fn cache_lock(&self) -> PathBuf {
        self.home.join("cache.lock")
    }
    pub fn audit_file(&self) -> PathBuf {
        self.home.join("audit.log")
    }
    pub fn runbooks_dir(&self) -> PathBuf {
        self.home.join("runbooks")
    }
    pub fn dashboard_url_file(&self) -> PathBuf {
        self.home.join("dashboard.url")
    }
    /// `pdctl watch`'s dedup state (0600).
    pub fn watch_state_file(&self) -> PathBuf {
        self.home.join("watch-state.json")
    }
    /// Output of agents started by `pdctl watch --agent`.
    pub fn watch_logs_dir(&self) -> PathBuf {
        self.home.join("watch-logs")
    }

    /// Create the folder (0700), fixing its mode if it already exists.
    pub fn ensure(&self) -> std::io::Result<()> {
        util::ensure_private_dir(&self.home)
    }
}

/// `config.json`: non-secret settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Config {
    /// `us` or `eu`.
    #[serde(default = "default_region")]
    pub region: String,
    /// Overrides the MCP endpoint (testing, private deployments).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    /// Overrides the REST API base used only for the snooze fallback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_base: Option<String>,
    /// Extra runbook folders.
    #[serde(default, alias = "runbook_sources")]
    pub runbook_dirs: Vec<String>,
    #[serde(default = "default_poll")]
    pub poll_seconds: u64,
    /// A pre-registered OAuth client id, if dynamic registration is not used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth_client_id: Option<String>,
    /// Local callback port for OAuth 2.1 redirects (defaults to 8765).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth_port: Option<u16>,
    /// Custom OAuth scopes to request instead of the curated default set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth_scopes: Option<Vec<String>>,
    /// Acting user email sent in `From:` headers when using a General Access key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_email: Option<String>,
}

fn default_region() -> String {
    "us".to_string()
}
fn default_poll() -> u64 {
    DEFAULT_POLL_SECONDS
}

impl Default for Config {
    fn default() -> Self {
        Self {
            region: default_region(),
            endpoint: None,
            api_base: None,
            runbook_dirs: Vec::new(),
            poll_seconds: DEFAULT_POLL_SECONDS,
            oauth_client_id: None,
            oauth_port: None,
            oauth_scopes: None,
            from_email: None,
        }
    }
}

impl Config {
    /// Load `config.json`, then apply `PAGERDUTY_REGION` / `PAGERDUTY_MCP_URL`.
    pub fn load(paths: &Paths) -> Self {
        let mut cfg: Config = std::fs::read_to_string(paths.config_file())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        if let Ok(r) = std::env::var("PAGERDUTY_REGION") {
            if let Some(r) = normalize_region(&r) {
                cfg.region = r.to_string();
            }
        }
        if let Ok(u) = std::env::var("PAGERDUTY_MCP_URL") {
            if !u.trim().is_empty() {
                cfg.endpoint = Some(u.trim().to_string());
            }
        }
        if let Ok(f) = std::env::var("PAGERDUTY_FROM_EMAIL") {
            let trimmed = f.trim();
            if !trimmed.is_empty() {
                cfg.from_email = Some(trimmed.to_string());
            }
        }
        if normalize_region(&cfg.region).is_none() {
            cfg.region = default_region();
        }
        if cfg.poll_seconds < 10 {
            cfg.poll_seconds = 10;
        }
        cfg
    }

    /// Load without environment overrides (for writing back).
    pub fn load_file(paths: &Paths) -> Self {
        std::fs::read_to_string(paths.config_file())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        paths.ensure()?;
        let text = serde_json::to_string_pretty(self).expect("config serializes");
        util::write_private(&paths.config_file(), format!("{text}\n").as_bytes())
    }

    pub fn endpoint(&self) -> String {
        if let Some(e) = &self.endpoint {
            return e.clone();
        }
        if self.region == "eu" {
            EU_MCP_ENDPOINT.to_string()
        } else {
            US_MCP_ENDPOINT.to_string()
        }
    }

    pub fn api_base(&self) -> String {
        if let Some(b) = &self.api_base {
            return b.trim_end_matches('/').to_string();
        }
        if self.region == "eu" {
            EU_API_BASE.to_string()
        } else {
            US_API_BASE.to_string()
        }
    }
}

pub fn normalize_region(r: &str) -> Option<&'static str> {
    match r.trim().to_ascii_lowercase().as_str() {
        "us" | "" => Some("us"),
        "eu" => Some("eu"),
        _ => None,
    }
}

/// OAuth tokens from `pdctl login`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct OAuthTokens {
    pub access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// Unix seconds; 0 when the server gave no expiry.
    #[serde(default)]
    pub expires_at: u64,
    pub token_endpoint: String,
    pub client_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
}

/// `credentials.json`: secrets only, 0600.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Credentials {
    /// A PagerDuty User API Token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth: Option<OAuthTokens>,
}

impl Credentials {
    /// Load `credentials.json`; `PAGERDUTY_USER_API_TOKEN` (or
    /// `PAGERDUTY_API_TOKEN`) wins over a stored token.
    pub fn load(paths: &Paths) -> Self {
        let mut c = Self::load_file(paths);
        for var in ["PAGERDUTY_USER_API_TOKEN", "PAGERDUTY_API_TOKEN"] {
            if let Ok(t) = std::env::var(var) {
                if !t.trim().is_empty() {
                    c.api_token = Some(t.trim().to_string());
                    break;
                }
            }
        }
        c
    }

    pub fn load_file(paths: &Paths) -> Self {
        std::fs::read_to_string(paths.credentials_file())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        paths.ensure()?;
        let text = serde_json::to_string_pretty(self).expect("credentials serialize");
        util::write_private(&paths.credentials_file(), format!("{text}\n").as_bytes())
    }

    pub fn is_configured(&self) -> bool {
        self.api_token.is_some() || self.oauth.is_some()
    }

    /// `token`, `oauth` or none. A token wins: it never expires mid-incident.
    pub fn auth_mode(&self) -> Option<&'static str> {
        if self.api_token.is_some() {
            Some("token")
        } else if self.oauth.is_some() {
            Some("oauth")
        } else {
            None
        }
    }
}

/// Is `url` acceptable as an endpoint: HTTPS, or plain HTTP on loopback only.
pub fn endpoint_allowed(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    if let Some(rest) = url.strip_prefix("http://") {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host);
        return matches!(host, "127.0.0.1" | "localhost" | "[::1]");
    }
    false
}

/// Repo-relative runbook folders, then configured ones, then the global one.
pub fn runbook_dirs(cfg: &Config, paths: &Paths, cwd: &Path) -> Vec<(PathBuf, &'static str)> {
    let mut out: Vec<(PathBuf, &'static str)> = Vec::new();
    let mut roots = vec![cwd.to_path_buf()];
    if let Some(root) = git_root(cwd) {
        if root != cwd {
            roots.push(root);
        }
    }
    for root in roots {
        for rel in [".pagerduty/runbooks", "docs/runbooks", "docs/operations"] {
            out.push((root.join(rel), "repo"));
        }
    }
    for d in &cfg.runbook_dirs {
        out.push((util::expand_tilde(d), "configured"));
    }
    out.push((paths.runbooks_dir(), "global"));
    let mut seen = std::collections::HashSet::new();
    out.retain(|(p, _)| seen.insert(p.clone()));
    out
}

fn git_root(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start);
    while let Some(dir) = cur {
        if dir.join(".git").exists() {
            return Some(dir.to_path_buf());
        }
        cur = dir.parent();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::testutil::temp_dir;

    #[test]
    fn config_round_trips_and_defaults() {
        let dir = temp_dir("config");
        let paths = Paths::at(dir.join("home"));
        let c = Config::load_file(&paths);
        assert_eq!(c, Config::default());
        assert_eq!(c.endpoint(), US_MCP_ENDPOINT);
        let c2 = Config {
            region: "eu".into(),
            ..Config::default()
        };
        c2.save(&paths).unwrap();
        let back = Config::load_file(&paths);
        assert_eq!(back.endpoint(), EU_MCP_ENDPOINT);
        assert_eq!(back.api_base(), EU_API_BASE);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = std::fs::metadata(&paths.home).unwrap().permissions().mode() & 0o777;
            assert_eq!(m, 0o700);
            let m = std::fs::metadata(paths.config_file())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(m, 0o600);
        }
    }

    #[test]
    fn runbook_sources_alias_is_accepted() {
        let c: Config = serde_json::from_str(r#"{"runbook_sources":["/x"]}"#).unwrap();
        assert_eq!(c.runbook_dirs, vec!["/x".to_string()]);
    }

    #[test]
    fn credentials_are_private_and_report_mode() {
        let dir = temp_dir("creds");
        let paths = Paths::at(dir.join("home"));
        let c = Credentials {
            api_token: Some("u+abc".into()),
            oauth: None,
        };
        c.save(&paths).unwrap();
        assert_eq!(Credentials::load_file(&paths).auth_mode(), Some("token"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = std::fs::metadata(paths.credentials_file())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(m, 0o600);
        }
    }

    #[test]
    fn endpoints_must_be_https_or_loopback() {
        assert!(endpoint_allowed("https://mcp.pagerduty.com/mcp"));
        assert!(endpoint_allowed("http://127.0.0.1:8080/mcp"));
        assert!(endpoint_allowed("http://localhost/mcp"));
        assert!(!endpoint_allowed("http://evil.example/mcp"));
        assert!(!endpoint_allowed("ftp://x"));
    }
}
