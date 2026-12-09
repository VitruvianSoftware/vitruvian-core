// Copyright (c) 2026 VitruvianSoftware
//
// SPDX-License-Identifier: MIT

use serde_json::{json, Value};

pub use vitruvian_openui::*;

pub fn to_openui_lang(state: &Value) -> String {
    let rules = state
        .get("rules")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let audit_log = state
        .get("auditLog")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let summary = state.get("summary").cloned().unwrap_or_else(|| json!({}));

    let total_rules = summary
        .get("totalRules")
        .and_then(|v| v.as_i64())
        .unwrap_or(rules.len() as i64);
    let enabled_rules = summary
        .get("enabledRules")
        .and_then(|v| v.as_i64())
        .unwrap_or_else(|| {
            rules
                .iter()
                .filter(|r| r.get("enabled").and_then(|v| v.as_bool()) != Some(false))
                .count() as i64
        });
    let block_rules = summary
        .get("blockRules")
        .and_then(|v| v.as_i64())
        .unwrap_or_else(|| {
            rules
                .iter()
                .filter(|r| {
                    r.get("enabled").and_then(|v| v.as_bool()) != Some(false)
                        && r.get("action").and_then(|v| v.as_str()) == Some("block")
                })
                .count() as i64
        });
    let blocked_events = summary
        .get("eventStats")
        .and_then(|s| s.get("blocked"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);

    let names: Vec<String> = rules
        .iter()
        .map(|r| openui_str(r.get("name").and_then(|v| v.as_str()).unwrap_or("")))
        .collect();
    let events: Vec<String> = rules
        .iter()
        .map(|r| openui_str(r.get("event").and_then(|v| v.as_str()).unwrap_or("bash")))
        .collect();
    let actions: Vec<String> = rules
        .iter()
        .map(|r| openui_str(r.get("action").and_then(|v| v.as_str()).unwrap_or("warn")))
        .collect();
    let statuses: Vec<String> = rules
        .iter()
        .map(|r| {
            let enabled = r.get("enabled").and_then(|v| v.as_bool()) != Some(false);
            openui_str(if enabled { "enabled" } else { "disabled" })
        })
        .collect();
    let patterns: Vec<String> = rules
        .iter()
        .map(|r| {
            if let Some(p) = r.get("pattern").and_then(|v| v.as_str()) {
                if !p.is_empty() {
                    return openui_str(p);
                }
            }
            let conds = r
                .get("conditions")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .map(|c| {
                            format!(
                                "{} {} {}",
                                c.get("field").and_then(|v| v.as_str()).unwrap_or(""),
                                c.get("operator").and_then(|v| v.as_str()).unwrap_or(""),
                                c.get("pattern").and_then(|v| v.as_str()).unwrap_or("")
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" && ")
                })
                .unwrap_or_default();
            openui_str(&conds)
        })
        .collect();

    let header = call(
        "Header",
        &[
            openui_str("Hookify Guardrails"),
            openui_str(&format!("{enabled_rules} active")),
            openui_str(if block_rules > 0 {
                "enforcing"
            } else {
                "advisory"
            }),
            openui_str(if block_rules > 0 { "info" } else { "neutral" }),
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
                        openui_str("Total Rules"),
                        total_rules.to_string(),
                        openui_str(&format!("{enabled_rules} enabled")),
                        openui_str("info"),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Block Rules"),
                        block_rules.to_string(),
                        openui_str("Hard blocks"),
                        openui_str(if block_rules > 0 {
                            "warning"
                        } else {
                            "neutral"
                        }),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Audit Events"),
                        audit_log.len().to_string(),
                        openui_str("Recent matches"),
                        openui_str("neutral"),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Blocked Actions"),
                        blocked_events.to_string(),
                        openui_str("Stopped by hookify"),
                        openui_str(if blocked_events > 0 {
                            "danger"
                        } else {
                            "success"
                        }),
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
                    &[openui_str("Rule"), list(&names), openui_str("mono")],
                ),
                call(
                    "Col",
                    &[openui_str("Event"), list(&events), openui_str("mono")],
                ),
                call("Col", &[openui_str("Action"), list(&actions)]),
                call("Col", &[openui_str("State"), list(&statuses)]),
                call(
                    "Col",
                    &[openui_str("Match"), list(&patterns), openui_str("mono")],
                ),
            ]),
            openui_str("No .gemini/hookify.*.local.md rules configured."),
        ],
    );

    [
        "# hookify state as OpenUI Lang v0.5".to_string(),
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
    fn to_openui_lang_serialises_hookify_rules_and_compiles_to_html() {
        let state = json!({
            "rules": [
                {
                    "name": "block-rm-rf",
                    "enabled": true,
                    "event": "bash",
                    "action": "block",
                    "pattern": "rm\\s+-rf"
                }
            ],
            "auditLog": [{ "decision": "block", "ruleName": "block-rm-rf" }],
            "summary": {
                "totalRules": 1,
                "enabledRules": 1,
                "blockRules": 1,
                "eventStats": { "blocked": 1 }
            }
        });

        let dsl = to_openui_lang(&state);
        assert!(dsl.contains("root = Card([header, kpis, table])"));

        let parsed = parse_openui_lang(&dsl, None);
        assert_eq!(parsed.root["$component"], "Card");

        let html = compile_to_html(
            &dsl,
            &RenderOpts {
                title: Some("Hookify Guardrails".to_string()),
                ..Default::default()
            },
        );
        assert!(html.contains("Hookify Guardrails"));
        assert!(html.contains("block-rm-rf"));
        assert!(html.contains("enforcing"));
    }
}
