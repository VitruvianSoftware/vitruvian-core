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

//! `server.json`, the connector's entry in the Official MCP Registry
//! (registry.modelcontextprotocol.io), against the release it describes. The
//! release workflow fills the version, the asset URL and the `.mcpb`'s hash in
//! before it publishes; this holds everything else that can drift, and the
//! registry's own rules (its docs: package-types.mdx and the server.json
//! schema, checked 2026-12-04) that can be checked offline.

use std::path::PathBuf;

use serde_json::Value;
use vitruvian_relay_connector::agents::NAME;
use vitruvian_relay_connector::update::REPO;
use vitruvian_relay_connector::version::Version;

use crate::mcpb::mcpb_name;

fn connector_file(rel: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("run under bazel test"))
        .join("_main/apps/suites/vitruvian-relay/connector")
        .join(rel)
}

fn json_file(rel: &str) -> Value {
    let p = connector_file(rel);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn server() -> Value {
    json_file("server.json")
}

fn text<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    path.iter()
        .fold(v, |v, k| &v[*k])
        .as_str()
        .unwrap_or_else(|| panic!("no string at {path:?}"))
}

fn package(v: &Value) -> &Value {
    let p = v["packages"].as_array().expect("packages");
    assert_eq!(p.len(), 1, "one package: the .mcpb");
    &p[0]
}

#[test]
fn the_entry_parses_with_what_the_registry_requires() {
    let s = server();
    assert_eq!(
        text(&s, &["$schema"]),
        "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json"
    );
    // The schema's required fields, and its limits.
    let name = text(&s, &["name"]);
    let (ns, rest) = name.split_once('/').expect("namespace/name");
    assert!(!rest.contains('/'));
    let ok = |c: char, extra: &str| c.is_ascii_alphanumeric() || extra.contains(c);
    assert!(ns.chars().all(|c| ok(c, ".-")) && rest.chars().all(|c| ok(c, "._-")));
    assert!((3..=200).contains(&name.len()));
    let desc = text(&s, &["description"]);
    assert!(
        (1..=100).contains(&desc.chars().count()),
        "{} characters",
        desc.chars().count()
    );
    assert!((1..=100).contains(&text(&s, &["title"]).chars().count()));
    assert!(text(&s, &["version"]).len() <= 255);
    assert!(text(&s, &["websiteUrl"]).starts_with("https://"));
    // Where the code is.
    assert_eq!(text(&s, &["repository", "source"]), "github");
    assert_eq!(
        text(&s, &["repository", "url"]),
        format!("https://github.com/{REPO}")
    );
    assert_eq!(
        text(&s, &["repository", "subfolder"]),
        "apps/suites/vitruvian-relay/connector"
    );
    assert!(
        connector_file("src/version.rs").is_file(),
        "the subfolder is the connector's"
    );
    // Only this key is kept by the official registry, and it is small.
    let meta = s["_meta"].as_object().expect("_meta");
    assert_eq!(
        meta.keys().collect::<Vec<_>>(),
        ["io.modelcontextprotocol.registry/publisher-provided"]
    );
    assert!(meta.values().next().unwrap().to_string().len() < 4096);
}

#[test]
fn it_says_plainly_what_this_is_and_that_vrelay_must_be_installed() {
    let s = server();
    let desc = text(&s, &["description"]).to_lowercase();
    assert!(
        desc.starts_with("check on and control vitruvian desktop relay"),
        "{desc}"
    );
    assert!(
        desc.contains("needs the vrelay connector installed"),
        "{desc}"
    );
    // The product's name, never the old one alone.
    assert!(
        !desc
            .replace("vitruvian desktop relay", "")
            .contains("vitruvian relay"),
        "{desc}"
    );
    // The install link is the page's website link, at the README's own heading.
    let site = text(&s, &["websiteUrl"]);
    assert_eq!(
        site,
        format!("https://github.com/{REPO}/tree/main/apps/suites/vitruvian-relay/connector#install-and-remove")
    );
    let readme = std::fs::read_to_string(connector_file("README.md")).unwrap();
    assert!(
        readme.lines().any(|l| l == "## Install and remove"),
        "the README has no Install and remove heading"
    );
    let publisher = &s["_meta"]["io.modelcontextprotocol.registry/publisher-provided"];
    assert_eq!(publisher["install"], site);
    assert!(publisher["requires"]
        .as_str()
        .unwrap()
        .contains("vrelay connector installed"));
}

#[test]
fn the_name_is_the_namespace_slack_uses_and_the_plugins_server_name() {
    let s = server();
    // Same casing as vitruvian-slack-mcp's, which is published.
    assert_eq!(
        text(&s, &["name"]),
        format!("io.github.VitruvianSoftware/{NAME}")
    );
    // The server every agent manifest starts is called the same.
    let mcp = json_file("plugin/.mcp.json");
    assert_eq!(
        mcp["mcpServers"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        [NAME]
    );
    for f in [
        "plugin/.claude-plugin/plugin.json",
        "plugin/.codex-plugin/plugin.json",
        "plugin/plugin.json",
        "plugin/gemini-extension.json",
        "plugin/claude-desktop/manifest.json",
    ] {
        assert_eq!(text(&json_file(f), &["name"]), NAME, "{f}");
    }
    assert_eq!(text(&s, &["name"]).rsplit('/').next().unwrap(), NAME);
}

#[test]
fn the_version_is_the_connectors_and_release_please_moves_it() {
    let s = server();
    assert_eq!(text(&s, &["version"]), Version::current().to_string());
    let config = json_file("release-please-config.json");
    let extra = config["packages"]["apps/suites/vitruvian-relay/connector"]["extra-files"]
        .as_array()
        .unwrap();
    assert!(
        extra.iter().any(|e| e["type"] == "json"
            && e["path"] == "server.json"
            && e["jsonpath"] == "$.version"),
        "server.json's version is not a release-please extra file: {extra:?}"
    );
}

#[test]
fn the_package_is_the_mcpb_publish_uploads_as_a_registry_package() {
    let s = server();
    let p = package(&s);
    assert_eq!(p["registryType"], "mcpb");
    assert_eq!(p["transport"], serde_json::json!({"type": "stdio"}));
    // A hash of the right shape (the release fills in the real one).
    let sha = text(p, &["fileSha256"]);
    assert!(
        sha.len() == 64 && sha.chars().all(|c| c.is_ascii_hexdigit()),
        "{sha}"
    );
    // The URL is the GitHub release asset `publish` uploads: the release's
    // tag, and `vitruvian-desktop-relay-mcp-<v>.mcpb`, for one and the same version. (The version
    // in the committed copy is a placeholder the workflow replaces.)
    let url = text(p, &["identifier"]);
    let prefix = format!("https://github.com/{REPO}/releases/download/");
    let rest = url
        .strip_prefix(&prefix)
        .unwrap_or_else(|| panic!("{url} is not a release asset of {REPO}"));
    let (tag, file) = rest.split_once('/').expect("tag/file");
    let version = Version::parse(
        tag.strip_prefix(vitruvian_relay_connector::version::TAG_PREFIX)
            .unwrap_or_else(|| panic!("{tag} is not a connector release tag")),
    )
    .unwrap();
    assert_eq!(tag, version.tag());
    assert_eq!(file, mcpb_name(&version));
    assert_eq!(
        url,
        format!("{prefix}{}/{}", version.tag(), mcpb_name(&version))
    );
    // The registry's one rule for the URL: it must contain "mcp".
    assert!(url.contains("mcp"));
    // And the registry takes MCPB from GitHub or GitLab releases only.
    assert!(url.starts_with("https://github.com/"));
}
