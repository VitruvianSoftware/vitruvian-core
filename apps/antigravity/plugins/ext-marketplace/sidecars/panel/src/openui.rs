// Copyright (c) 2026 VitruvianSoftware
//
// SPDX-License-Identifier: MIT

use serde_json::{json, Value};

pub use vitruvian_openui::*;

pub fn to_openui_lang(state: &Value) -> String {
    let plugins = state
        .get("plugins")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let summary = state.get("summary").cloned().unwrap_or_else(|| json!({}));

    let total_catalog = summary
        .get("totalCatalog")
        .and_then(|v| v.as_i64())
        .unwrap_or_else(|| {
            plugins
                .iter()
                .filter(|p| {
                    p.get("inCatalog")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                })
                .count() as i64
        });
    let installed_count = summary
        .get("installedCount")
        .and_then(|v| v.as_i64())
        .unwrap_or_else(|| {
            plugins
                .iter()
                .filter(|p| {
                    p.get("installed")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                })
                .count() as i64
        });
    let enabled_count = summary
        .get("enabledCount")
        .and_then(|v| v.as_i64())
        .unwrap_or_else(|| {
            plugins
                .iter()
                .filter(|p| p.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false))
                .count() as i64
        });
    let skills_count = summary
        .get("totalSkills")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let hooks_count = summary
        .get("totalHooks")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);

    let names: Vec<String> = plugins
        .iter()
        .map(|p| openui_str(p.get("name").and_then(|v| v.as_str()).unwrap_or("")))
        .collect();
    let versions: Vec<String> = plugins
        .iter()
        .map(|p| {
            let v = p.get("version").and_then(|v| v.as_str()).unwrap_or("—");
            let v = if v.is_empty() { "—" } else { v };
            openui_str(v)
        })
        .collect();
    let statuses: Vec<String> = plugins
        .iter()
        .map(|p| {
            let installed = p
                .get("installed")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let enabled = p.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
            if !installed {
                openui_str("Available")
            } else if enabled {
                openui_str("Enabled")
            } else {
                openui_str("Disabled")
            }
        })
        .collect();
    let capabilities: Vec<String> = plugins
        .iter()
        .map(|p| {
            let mut caps = Vec::new();
            let skills_len = p
                .get("skills")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            if skills_len > 0 {
                caps.push(format!("{skills_len} skill(s)"));
            }
            let hooks_len = p
                .get("hooks")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            if hooks_len > 0 {
                caps.push(format!("{hooks_len} hook(s)"));
            }
            if p.get("hasSidecar")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                caps.push("sidecar".to_string());
            }
            let joined = if caps.is_empty() {
                "—".to_string()
            } else {
                caps.join(" · ")
            };
            openui_str(&joined)
        })
        .collect();
    let descriptions: Vec<String> = plugins
        .iter()
        .map(|p| openui_str(p.get("description").and_then(|v| v.as_str()).unwrap_or("")))
        .collect();

    let header = call(
        "Header",
        &[
            openui_str("Extensions Marketplace"),
            openui_str("Antigravity Plugins"),
            openui_str(&format!("{enabled_count}/{total_catalog} enabled")),
            openui_str(if enabled_count > 0 {
                "success"
            } else {
                "neutral"
            }),
        ],
    );

    let kpis = call(
        "Grid",
        &[
            "4".to_string(),
            list(&[
                call(
                    "Kpi",
                    &[
                        openui_str("Catalog Plugins"),
                        total_catalog.to_string(),
                        openui_str("First-party Vitruvian"),
                        openui_str("info"),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Installed"),
                        installed_count.to_string(),
                        openui_str("On local disk"),
                        openui_str("success"),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Enabled"),
                        enabled_count.to_string(),
                        openui_str("Active in config.json"),
                        openui_str("success"),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Skills & Hooks"),
                        (skills_count + hooks_count).to_string(),
                        openui_str(&format!("{skills_count} skills · {hooks_count} hooks")),
                        openui_str("info"),
                    ],
                ),
            ]),
        ],
    );

    let table = call(
        "Table",
        &[
            list(&[
                call(
                    "Col",
                    &[openui_str("Plugin"), list(&names), openui_str("mono")],
                ),
                call(
                    "Col",
                    &[openui_str("Version"), list(&versions), openui_str("mono")],
                ),
                call("Col", &[openui_str("Status"), list(&statuses)]),
                call("Col", &[openui_str("Surfaces"), list(&capabilities)]),
                call("Col", &[openui_str("Description"), list(&descriptions)]),
            ]),
            openui_str("No plugins found in catalog."),
        ],
    );

    [
        "# ext-marketplace state as OpenUI Lang v0.5".to_string(),
        "root = Card([header, kpis, table])".to_string(),
        format!("header = {header}"),
        format!("kpis = {kpis}"),
        format!("table = {table}"),
        String::new(),
    ]
    .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_openui_lang_serialises_marketplace_state_and_compiles_to_html() {
        let state = json!({
            "plugins": [
                {
                    "name": "gh-watch",
                    "version": "1.6.0",
                    "installed": true,
                    "enabled": true,
                    "inCatalog": true,
                    "skills": ["gh-watch"],
                    "hooks": ["PostToolUse"],
                    "hasSidecar": true,
                    "description": "Watch GitHub PRs"
                }
            ],
            "summary": {
                "totalCatalog": 9,
                "installedCount": 9,
                "enabledCount": 9,
                "totalSkills": 9,
                "totalHooks": 12
            }
        });

        let dsl = to_openui_lang(&state);
        assert!(dsl.contains("root = Card([header, kpis, table])"));

        let parsed = parse_openui_lang(&dsl, None);
        assert_eq!(parsed.root["$component"], "Card");

        let html = compile_to_html(
            &dsl,
            &RenderOpts {
                title: Some("Extensions Marketplace".to_string()),
                ..Default::default()
            },
        );
        assert!(html.contains("Extensions Marketplace"));
        assert!(html.contains("gh-watch"));
        assert!(html.contains("Watch GitHub PRs"));
    }
}
