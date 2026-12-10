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

//! `vitruvian-pagerduty-mcp`: a thin wrapper around PagerDuty's official
//! remote Streamable HTTP MCP server.
//!
//! * [`remote_mcp`] talks to `https://mcp.pagerduty.com/mcp` (or the EU one).
//! * [`mcp`] is the local stdio MCP server agents launch with `pdctl mcp`: it
//!   proxies the official tools and adds local runbook tools.
//! * [`actions`] builds the normalized snapshot the dashboard, the Antigravity
//!   sidecar and the Atrium extension read, and runs incident actions.
//! * [`audit`] is the fail-closed audit log every write goes through.
//! * [`watch`] is `pdctl watch`: poll, dedup, notify or hand incidents to a
//!   headless agent CLI.

pub mod actions;
pub mod audit;
pub mod auth;
pub mod cache;
pub mod cli;
pub mod config;
pub mod dashboard;
pub mod install;
pub mod mcp;
pub mod remote_mcp;
pub mod rest_backend;
pub mod runbooks;
pub mod util;
pub mod watch;

/// The crate version, which is also the plugin version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The dashboard UI, shared with the Antigravity sidecar.
pub const PANEL_INDEX_HTML: &str = include_str!("../plugin/sidecars/panel/index.html");
pub const PANEL_APP_JS: &str = include_str!("../plugin/sidecars/panel/app.js");
pub const PANEL_STYLES_CSS: &str = include_str!("../plugin/sidecars/panel/styles.css");

#[cfg(test)]
mod release_tests {
    use serde_json::Value;

    fn version_of(text: &str) -> String {
        let v: Value = serde_json::from_str(text).expect("valid JSON");
        v.get("version")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    #[test]
    fn bazel_and_cargo_agree_on_the_version() {
        // BUILD sets `version` for Bazel; Cargo reads Cargo.toml.
        let cargo = include_str!("../Cargo.toml");
        assert!(
            cargo.contains(&format!("\nversion = \"{}\"\n", super::VERSION)),
            "Cargo.toml version != {}",
            super::VERSION
        );
    }

    #[test]
    fn plugin_manifests_carry_the_crate_version() {
        for (name, text) in [
            ("plugin/plugin.json", include_str!("../plugin/plugin.json")),
            (
                "plugin/.claude-plugin/plugin.json",
                include_str!("../plugin/.claude-plugin/plugin.json"),
            ),
            (
                "plugin/.codex-plugin/plugin.json",
                include_str!("../plugin/.codex-plugin/plugin.json"),
            ),
        ] {
            assert_eq!(version_of(text), super::VERSION, "{name}");
        }
    }

    #[test]
    fn marketplace_lists_the_plugin_at_the_crate_version() {
        // `claude plugin marketplace add VitruvianSoftware/vitruvian-pagerduty-mcp`
        // reads this file from the mirror; a stale version here leaves
        // `claude plugin update` thinking an old release is the latest.
        let m: Value =
            serde_json::from_str(include_str!("../.claude-plugin/marketplace.json")).unwrap();
        assert_eq!(m["name"], "vitruvian-pagerduty-mcp");
        let p = &m["plugins"][0];
        assert_eq!(p["name"], "vitruvian-pagerduty-mcp");
        assert_eq!(p["source"], "./plugin");
        assert_eq!(p["version"], super::VERSION);
        let manifest: Value = serde_json::from_str(include_str!("../plugin/plugin.json")).unwrap();
        for k in ["description", "keywords", "license", "repository"] {
            assert_eq!(p[k], manifest[k], "{k}");
        }
    }

    #[test]
    fn every_mcp_config_starts_pdctl_mcp() {
        for (name, text) in [
            (
                "plugin/mcp_config.json",
                include_str!("../plugin/mcp_config.json"),
            ),
            ("plugin/.mcp.json", include_str!("../plugin/.mcp.json")),
        ] {
            assert!(text.contains("pdctl"), "{name} should launch pdctl");
            assert!(text.contains("mcp"), "{name} should run `pdctl mcp`");
            let _: Value = serde_json::from_str(text).expect(name);
        }
    }

    #[test]
    fn panel_assets_are_embedded() {
        assert!(
            super::PANEL_INDEX_HTML.contains("<html") || super::PANEL_INDEX_HTML.contains("<!")
        );
        assert!(!super::PANEL_APP_JS.is_empty());
        assert!(!super::PANEL_STYLES_CSS.is_empty());
    }
}
