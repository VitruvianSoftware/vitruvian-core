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

//! sync.py, catalogue.py and registry.py in Rust: the same files, byte for
//! byte, the same output, and the same exit status. It takes only std.
//!
//! Python is modelled where the scripts lean on it: `pystr` is a `str`
//! (code points, lone surrogates and all), `json` is CPython's scanner and
//! encoder with the values they return, and `pyfs` is `os.path`, `pathlib`
//! and `open()` with the exceptions Python 3.12 raises. When Python would
//! stop with a traceback the port writes its last line, which is Python's.

pub mod catalogue;
pub mod json;
pub mod pyerr;
pub mod pyfs;
pub mod pystr;
pub mod registry;
pub mod sync;
pub mod unicode_tables;

/// sync_test.py's tests that read the repository, against the committed
/// files: run by `bazel test`, whose runfiles hold them.
#[cfg(test)]
mod in_sync_tests {
    use crate::json::{self, Value};
    use crate::pystr::PyStr;
    use crate::{pyfs, registry, sync};

    fn under_bazel() -> bool {
        std::env::var_os("TEST_SRCDIR").is_some()
    }

    fn root() -> PyStr {
        PyStr::from(".")
    }

    /// test_the_committed_files_are_what_sync_writes.
    #[test]
    fn the_committed_files_are_what_sync_writes() {
        if !under_bazel() {
            return;
        }
        assert_eq!(
            sync::stale(&root()).map_err(|e| e.last_line()),
            Ok(Vec::new()),
            "run: bazel run //tools/sync-site-tools:sync"
        );
    }

    /// test_no_copied_file_is_bumped_by_a_release.
    #[test]
    fn no_copied_file_is_bumped_by_a_release() {
        if !under_bazel() {
            return;
        }
        let config = json::loads(
            &pyfs::read_text(&PyStr::from(
                "packages/vitruvian-sdk/release-please-config.json",
            ))
            .unwrap(),
        )
        .unwrap();
        let extra = config
            .subscript("packages")
            .and_then(|p| p.subscript("packages/vitruvian-sdk"))
            .and_then(|p| p.subscript("extra-files"))
            .unwrap()
            .iterate()
            .unwrap();
        assert!(!extra.is_empty());
        let bumped: Vec<String> = extra
            .iter()
            .map(|entry| match entry {
                Value::Str(path) => path.to_string_lossy(),
                other => other.subscript("path").unwrap().py_str().to_string_lossy(),
            })
            .collect();
        let copied = sync::sources();
        let both: Vec<&String> = bumped.iter().filter(|b| copied.contains(b)).collect();
        assert!(
            both.is_empty(),
            "a release bumps a file the site copies: {:?}",
            both
        );
    }

    /// test_registry_discovers_all_plugins_and_renders_marketplaces.
    #[test]
    fn registry_discovers_all_plugins_and_renders_marketplaces() {
        if !under_bazel() {
            return;
        }
        let extensions = registry::discover_all(&root()).unwrap();
        let ids: Vec<String> = extensions
            .iter()
            .map(|e| e.id.py_str().to_string_lossy())
            .collect();
        for expected in [
            "ext-marketplace",
            "gh-watch",
            "worktree-band",
            "ralph-loop",
            "hookify",
            "security-guidance",
            "receipts-report",
            "live-context",
            "savvy-fleet",
            "vitruvian-roborock-mcp",
            "vitruvian-tesla-mcp",
            "vitruvian-pagerduty-mcp",
            "vitruvian-desktop-relay-mcp",
            "vitruvian-code",
            "vitruvian-slack-mcp",
            "devx",
        ] {
            assert!(ids.iter().any(|id| id == expected), "{}", expected);
        }
        let claude = registry::render_claude_marketplace_json(&extensions).unwrap();
        let claude = json::loads(&crate::pystr::decode_utf8(&claude).unwrap()).unwrap();
        let names: Vec<String> = claude
            .subscript("plugins")
            .unwrap()
            .iterate()
            .unwrap()
            .iter()
            .map(|p| p.subscript("name").unwrap().py_str().to_string_lossy())
            .collect();
        for expected in [
            "ext-marketplace",
            "gh-watch",
            "vitruvian-roborock-mcp",
            "vitruvian-tesla-mcp",
            "vitruvian-pagerduty-mcp",
            "vitruvian-desktop-relay-mcp",
        ] {
            assert!(names.iter().any(|n| n == expected), "{}", expected);
        }
        let ai = registry::render_ai_catalog_json(&extensions).unwrap();
        let ai = json::loads(&crate::pystr::decode_utf8(&ai).unwrap()).unwrap();
        assert_eq!(
            ai.subscript("extensions").unwrap().iterate().unwrap().len(),
            extensions.len()
        );
    }

    /// The `/downloads/#<id>` links in `text` whose id `_data/downloads.yml`
    /// has no item for: the page has no such anchor.
    fn dangling_download_links(text: &str, downloads: &str) -> Vec<String> {
        text.match_indices("/downloads/#")
            .map(|(at, _)| {
                text[at + "/downloads/#".len()..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                    .collect::<String>()
            })
            .filter(|id| !downloads.contains(&format!("- id: {id}\n")))
            .collect()
    }

    /// A link to `/downloads/#<id>` is only good once `_data/downloads.yml` has
    /// an item with that id. (The Desktop Relay's entry arrives with its first
    /// release, by `sync-downloads`; its links switch from the README to the
    /// downloads page in the same change.)
    #[test]
    fn no_site_link_points_at_a_downloads_anchor_that_is_not_there() {
        // The check itself: a link to an id that is not there is found.
        let downloads = "      - id: vitruvian-code\n      - id: other\n";
        assert_eq!(
            dangling_download_links(
                "open https://x/downloads/#vitruvian-code and https://x/downloads/#not-yet-there",
                downloads
            ),
            ["not-yet-there"]
        );
        assert!(dangling_download_links("no links here", downloads).is_empty());
        // And the site's own files have none.
        if !under_bazel() {
            return;
        }
        let read = |p: &str| -> String {
            pyfs::read_text(&PyStr::from(p))
                .unwrap_or_else(|_| panic!("cannot read {p}"))
                .to_string_lossy()
        };
        let downloads = read("apps/web/vitruviansoftware-dev/_data/downloads.yml");
        for file in [
            "apps/web/vitruviansoftware-dev/_data/extensions.yml",
            "apps/web/vitruviansoftware-dev/_data/projects.yml",
            "apps/web/vitruviansoftware-dev/ai/catalog.json",
        ] {
            assert_eq!(
                dangling_download_links(&read(file), &downloads),
                Vec::<String>::new(),
                "{file}"
            );
        }
    }

    /// Vitruvian Desktop Relay's listing, in every place a person or an agent
    /// can see it, against the plugin's own manifests: one id, one title, one
    /// description, and the old name nowhere user-facing. The literals here
    /// are the single statement of what they must be.
    #[test]
    fn the_desktop_relay_listing_carries_one_id_title_and_description() {
        if !under_bazel() {
            return;
        }
        const ID: &str = "vitruvian-desktop-relay-mcp";
        const TITLE: &str = "Vitruvian Desktop Relay MCP";
        const DESC: &str = "Check on and control Vitruvian Desktop Relay on this Mac. Needs the vrelay connector installed.";
        const DIR: &str = "apps/suites/vitruvian-relay/connector";
        let read = |p: &str| -> String {
            pyfs::read_text(&PyStr::from(p))
                .unwrap_or_else(|_| panic!("cannot read {p}"))
                .to_string_lossy()
        };
        let load = |p: &str| {
            json::loads(&PyStr::from(read(p).as_str()))
                .unwrap_or_else(|_| panic!("{p} is not JSON"))
        };
        let text = |v: &Value, path: &[&str]| -> String {
            let mut cur = v;
            for k in path {
                cur = cur
                    .subscript(k)
                    .unwrap_or_else(|_| panic!("no {k} in {path:?}"));
            }
            cur.py_str().to_string_lossy()
        };
        let keys = |v: &Value| -> Vec<String> {
            match v {
                Value::Dict(items) => items.iter().map(|(k, _)| k.to_string_lossy()).collect(),
                _ => panic!("not an object"),
            }
        };

        // The plugin's manifests.
        for f in [
            "plugin/plugin.json",
            "plugin/.claude-plugin/plugin.json",
            "plugin/.codex-plugin/plugin.json",
            "plugin/claude-desktop/manifest.json",
        ] {
            let m = load(&format!("{DIR}/{f}"));
            assert_eq!(text(&m, &["name"]), ID, "{f}");
            assert_eq!(text(&m, &["description"]), DESC, "{f}");
        }
        let codex = load(&format!("{DIR}/plugin/.codex-plugin/plugin.json"));
        assert_eq!(text(&codex, &["interface", "displayName"]), TITLE);
        assert_eq!(text(&codex, &["interface", "shortDescription"]), DESC);
        let desktop = load(&format!("{DIR}/plugin/claude-desktop/manifest.json"));
        assert_eq!(text(&desktop, &["display_name"]), TITLE);
        // Claude Code's file keys the server by the plugin's name; Antigravity's
        // by `vrelay` (its tool names are mcp_<plugin>_<server>_<tool>, capped at
        // 64 characters; connector/src/agents.rs ANTIGRAVITY_SERVER).
        for (f, key) in [
            ("plugin/.mcp.json", ID),
            ("plugin/mcp_config.json", "vrelay"),
        ] {
            let m = load(&format!("{DIR}/{f}"));
            assert_eq!(keys(m.subscript("mcpServers").unwrap()), [key], "{f}");
        }

        // The registry entry.
        let server = load(&format!("{DIR}/server.json"));
        assert_eq!(
            text(&server, &["name"]),
            format!("io.github.VitruvianSoftware/{ID}")
        );
        assert_eq!(text(&server, &["title"]), TITLE);
        assert_eq!(text(&server, &["description"]), DESC);
        let pkg = server.subscript("packages").unwrap().iterate().unwrap();
        assert!(text(&pkg[0], &["identifier"]).contains(&format!("/{ID}-")));

        // The marketplaces (Claude Code), the same file twice.
        let root_market = read(".claude-plugin/marketplace.json");
        assert_eq!(
            root_market,
            read("apps/web/vitruviansoftware-dev/.claude-plugin/marketplace.json")
        );
        let market = json::loads(&PyStr::from(root_market.as_str())).unwrap();
        let entries: Vec<Value> = market
            .subscript("plugins")
            .unwrap()
            .iterate()
            .unwrap()
            .into_iter()
            .filter(|p| text(p, &["name"]) == ID)
            .collect();
        assert_eq!(entries.len(), 1, "{ID} is listed once in the marketplace");
        assert_eq!(text(&entries[0], &["description"]), DESC);
        assert_eq!(text(&entries[0], &["source"]), format!("./{DIR}/plugin"));

        // The site's catalog and data files.
        let catalog = load("apps/web/vitruviansoftware-dev/ai/catalog.json");
        let ext: Vec<Value> = catalog
            .subscript("extensions")
            .unwrap()
            .iterate()
            .unwrap()
            .into_iter()
            .filter(|e| text(e, &["id"]) == ID)
            .collect();
        assert_eq!(ext.len(), 1, "{ID} is listed once in the catalog");
        assert_eq!(text(&ext[0], &["name"]), TITLE);
        assert_eq!(text(&ext[0], &["summary"]), DESC);
        assert_eq!(text(&ext[0], &["status"]), "in-development");
        let ecosystems: Vec<String> = ext[0]
            .subscript("ecosystems")
            .unwrap()
            .iterate()
            .unwrap()
            .iter()
            .map(|e| e.py_str().to_string_lossy())
            .collect();
        for want in [
            "claude-code",
            "claude-desktop",
            "codex-opencode",
            "antigravity",
            "mcp",
        ] {
            assert!(
                ecosystems.iter().any(|e| e == want),
                "no {want} in {ecosystems:?}"
            );
        }
        // Gemini CLI is deprecated: it is no longer a target of the plugin.
        assert!(
            !ecosystems.iter().any(|e| e == "gemini-cli"),
            "gemini-cli is back in {ecosystems:?}"
        );
        let installs = ext[0].subscript("installs").unwrap().iterate().unwrap();
        // It leads with installing the connector, which links to its install
        // instructions (the README) until the downloads page has an entry.
        assert!(text(&installs[0], &["label"]).contains("install the connector"));
        assert!(text(&installs[0], &["command"]).contains("connector/README.md#install-and-remove"));
        let yml = read("apps/web/vitruviansoftware-dev/_data/extensions.yml");
        for line in [
            format!("  - id: \"{ID}\""),
            format!("    name: \"{TITLE}\""),
            format!("    summary: \"{DESC}\""),
        ] {
            assert!(yml.contains(&line), "extensions.yml lacks {line}");
        }
        let projects = read("apps/web/vitruviansoftware-dev/_data/projects.yml");
        assert!(projects.contains("  - name: Vitruvian Desktop Relay\n"));
        assert!(projects.contains(&format!("claude plugin install {ID}")));

        // The old name appears nowhere a person or an agent reads it, except in
        // paths and in the release's tag, which keep it.
        let mut texts: Vec<(String, String)> = vec![
            ("server.json".into(), read(&format!("{DIR}/server.json"))),
            (".claude-plugin/marketplace.json".into(), root_market),
            ("extensions.yml".into(), yml),
            (
                "catalog.json".into(),
                read("apps/web/vitruviansoftware-dev/ai/catalog.json"),
            ),
        ];
        let at = projects
            .find("  - name: Vitruvian Desktop Relay\n")
            .unwrap();
        let entry = &projects[at..];
        texts.push((
            "projects.yml (its entry)".into(),
            entry[..entry[1..]
                .find("\n  - name:")
                .map_or(entry.len(), |i| i + 1)]
                .to_string(),
        ));
        for f in [
            "plugin/plugin.json",
            "plugin/.claude-plugin/plugin.json",
            "plugin/.codex-plugin/plugin.json",
            "plugin/.mcp.json",
            "plugin/mcp_config.json",
            "plugin/claude-desktop/manifest.json",
            "plugin/claude-desktop/server/launch.sh",
            "plugin/skills/vrelay-setup/SKILL.md",
            "plugin/skills/vrelay-control/SKILL.md",
        ] {
            texts.push((f.into(), read(&format!("{DIR}/{f}"))));
        }
        for (what, body) in texts {
            let kept = body
                .replace("apps/suites/vitruvian-relay", "")
                .replace("vitruvian-relay-connector", "");
            assert!(!kept.contains("vitruvian-relay"), "{what} has the old id");
            assert!(
                !kept
                    .replace("Vitruvian Desktop Relay", "")
                    .contains("Vitruvian Relay"),
                "{what} says Vitruvian Relay"
            );
        }
    }

    /// test_every_service_has_its_words.
    #[test]
    fn every_service_has_its_words() {
        if !under_bazel() {
            return;
        }
        let schema =
            json::loads(&pyfs::read_text(&PyStr::from("catalog/catalog.schema.json")).unwrap())
                .unwrap();
        let services = schema
            .subscript("$defs")
            .and_then(|d| d.subscript("tool"))
            .and_then(|d| d.subscript("properties"))
            .and_then(|d| d.subscript("uses"))
            .and_then(|d| d.subscript("items"))
            .and_then(|d| d.subscript("enum"))
            .unwrap()
            .iterate()
            .unwrap();
        let mut want: Vec<String> = services
            .iter()
            .map(|v| v.py_str().to_string_lossy())
            .collect();
        let mut have: Vec<String> = crate::catalogue::USES
            .iter()
            .map(|(k, _)| k.to_string())
            .collect();
        want.sort();
        have.sort();
        assert_eq!(have, want);
    }
}
