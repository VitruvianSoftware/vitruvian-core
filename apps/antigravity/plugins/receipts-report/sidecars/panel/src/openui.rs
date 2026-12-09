// Copyright (c) 2026 VitruvianSoftware
//
// SPDX-License-Identifier: MIT

use serde_json::{json, Value};

pub use vitruvian_openui::*;

pub fn to_openui_lang(state: &Value) -> String {
    let projects = state
        .get("projects")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let totals = state.get("totals").cloned().unwrap_or_else(|| json!({}));

    let session_count = totals
        .get("sessionCount")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let total_turns = totals
        .get("totalTurns")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let total_tool_calls = totals
        .get("totalToolCalls")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let estimated_tokens = totals
        .get("estimatedTokens")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let files_touched = totals
        .get("filesTouchedCount")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);

    let names: Vec<String> = projects
        .iter()
        .map(|p| openui_str(p.get("project").and_then(|v| v.as_str()).unwrap_or("")))
        .collect();
    let sessions: Vec<String> = projects
        .iter()
        .map(|p| {
            p.get("sessionCount")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .to_string()
        })
        .collect();
    let turns: Vec<String> = projects
        .iter()
        .map(|p| {
            p.get("totalTurns")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .to_string()
        })
        .collect();
    let tools: Vec<String> = projects
        .iter()
        .map(|p| {
            p.get("totalToolCalls")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .to_string()
        })
        .collect();
    let tokens: Vec<String> = projects
        .iter()
        .map(|p| {
            p.get("estimatedTokens")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .to_string()
        })
        .collect();
    let files: Vec<String> = projects
        .iter()
        .map(|p| {
            p.get("filesTouchedCount")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .to_string()
        })
        .collect();

    let header = call(
        "Header",
        &[
            openui_str("Receipts Report"),
            openui_str("Local Session Analytics"),
            openui_str(&format!("{session_count} sessions")),
            openui_str(if session_count > 0 { "info" } else { "neutral" }),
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
                        openui_str("Sessions"),
                        session_count.to_string(),
                        openui_str(&format!("{} projects", projects.len())),
                        openui_str("info"),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Total Turns"),
                        total_turns.to_string(),
                        openui_str(&format!("{total_tool_calls} tool calls")),
                        openui_str("info"),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Estimated Tokens"),
                        estimated_tokens.to_string(),
                        openui_str("From local transcripts"),
                        openui_str("success"),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Files Touched"),
                        files_touched.to_string(),
                        openui_str("Unique files"),
                        openui_str("neutral"),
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
                    &[openui_str("Project"), list(&names), openui_str("mono")],
                ),
                call(
                    "Col",
                    &[
                        openui_str("Sessions"),
                        list(&sessions),
                        openui_str("number"),
                    ],
                ),
                call(
                    "Col",
                    &[openui_str("Turns"), list(&turns), openui_str("number")],
                ),
                call(
                    "Col",
                    &[openui_str("Tool Calls"), list(&tools), openui_str("number")],
                ),
                call(
                    "Col",
                    &[
                        openui_str("Est. Tokens"),
                        list(&tokens),
                        openui_str("number"),
                    ],
                ),
                call(
                    "Col",
                    &[openui_str("Files"), list(&files), openui_str("number")],
                ),
            ]),
            openui_str("No session transcripts found yet."),
        ],
    );

    [
        "# receipts-report state as OpenUI Lang v0.5".to_string(),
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
    fn to_openui_lang_serialises_receipts_state_and_compiles_to_html() {
        let state = json!({
            "projects": [
                {
                    "project": "vitruvian-core",
                    "sessionCount": 2,
                    "totalTurns": 10,
                    "totalToolCalls": 18,
                    "estimatedTokens": 12400,
                    "filesTouchedCount": 7
                }
            ],
            "totals": {
                "sessionCount": 2,
                "totalTurns": 10,
                "totalToolCalls": 18,
                "estimatedTokens": 12400,
                "filesTouchedCount": 7
            }
        });

        let dsl = to_openui_lang(&state);
        assert!(dsl.contains("root = Card([header, kpis, table])"));

        let parsed = parse_openui_lang(&dsl, None);
        assert_eq!(parsed.root["$component"], "Card");

        let html = compile_to_html(
            &dsl,
            &RenderOpts {
                title: Some("Receipts Report".to_string()),
                ..Default::default()
            },
        );
        assert!(html.contains("Receipts Report"));
        assert!(html.contains("vitruvian-core"));
        assert!(html.contains("12400"));
    }
}
