// Copyright (c) 2026 VitruvianSoftware
//
// SPDX-License-Identifier: MIT

use serde_json::{json, Value};

pub use vitruvian_openui::*;

pub fn to_openui_lang(state: &Value) -> String {
    let loops = state
        .get("loops")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let counts = state.get("counts").cloned().unwrap_or_else(|| json!({}));

    let active_count = counts
        .get("active")
        .and_then(|v| v.as_i64())
        .unwrap_or_else(|| {
            loops
                .iter()
                .filter(|l| l.get("status").and_then(|v| v.as_str()) == Some("active"))
                .count() as i64
        });
    let completed_count = counts
        .get("completed")
        .and_then(|v| v.as_i64())
        .unwrap_or_else(|| {
            loops
                .iter()
                .filter(|l| l.get("status").and_then(|v| v.as_str()) == Some("completed"))
                .count() as i64
        });
    let capped_count = counts
        .get("capped")
        .and_then(|v| v.as_i64())
        .unwrap_or_else(|| {
            loops
                .iter()
                .filter(|l| l.get("status").and_then(|v| v.as_str()) == Some("capped"))
                .count() as i64
        });
    let total_iterations = counts
        .get("totalIterations")
        .and_then(|v| v.as_i64())
        .unwrap_or_else(|| {
            loops
                .iter()
                .map(|l| l.get("iteration").and_then(|v| v.as_i64()).unwrap_or(0))
                .sum()
        });

    let ids: Vec<String> = loops
        .iter()
        .map(|l| openui_str(l.get("id").and_then(|v| v.as_str()).unwrap_or("")))
        .collect();
    let statuses: Vec<String> = loops
        .iter()
        .map(|l| {
            openui_str(
                l.get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown"),
            )
        })
        .collect();
    let progress: Vec<String> = loops
        .iter()
        .map(|l| {
            let iter = l.get("iteration").and_then(|v| v.as_i64()).unwrap_or(0);
            let max_iter = l
                .get("maxIterations")
                .and_then(|v| v.as_i64())
                .unwrap_or(10);
            openui_str(&format!("{iter}/{max_iter}"))
        })
        .collect();
    let promises: Vec<String> = loops
        .iter()
        .map(|l| {
            let p = l
                .get("completionPromise")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("—");
            openui_str(p)
        })
        .collect();
    let prompts: Vec<String> = loops
        .iter()
        .map(|l| {
            let s: String = l
                .get("prompt")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .chars()
                .take(80)
                .collect();
            openui_str(&s)
        })
        .collect();

    let badge_text = if active_count > 0 {
        format!("{active_count} active")
    } else if completed_count > 0 {
        format!("{completed_count} completed")
    } else {
        "idle".to_string()
    };
    let badge_tone = if active_count > 0 {
        "info"
    } else if completed_count > 0 {
        "success"
    } else {
        "neutral"
    };

    let header = call(
        "Header",
        &[
            openui_str("Ralph Loop"),
            openui_str("Iterative Autonomy"),
            openui_str(&badge_text),
            openui_str(badge_tone),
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
                        openui_str("Active Loops"),
                        active_count.to_string(),
                        openui_str("Currently running"),
                        openui_str(if active_count > 0 { "info" } else { "neutral" }),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Completed"),
                        completed_count.to_string(),
                        openui_str("Promise satisfied"),
                        openui_str("success"),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Capped"),
                        capped_count.to_string(),
                        openui_str("Reached max iterations"),
                        openui_str(if capped_count > 0 {
                            "warning"
                        } else {
                            "neutral"
                        }),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Total Iterations"),
                        total_iterations.to_string(),
                        openui_str("Across all loops"),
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
                    &[openui_str("Loop ID"), list(&ids), openui_str("mono")],
                ),
                call("Col", &[openui_str("Status"), list(&statuses)]),
                call(
                    "Col",
                    &[openui_str("Iteration"), list(&progress), openui_str("mono")],
                ),
                call(
                    "Col",
                    &[openui_str("Promise"), list(&promises), openui_str("mono")],
                ),
                call("Col", &[openui_str("Task Prompt"), list(&prompts)]),
            ]),
            openui_str("No Ralph loops recorded yet."),
        ],
    );

    [
        "# ralph-loop state as OpenUI Lang v0.5".to_string(),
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
    fn to_openui_lang_serialises_ralph_loop_state_and_compiles_to_html() {
        let state = json!({
            "loops": [
                {
                    "id": "conv-1",
                    "status": "active",
                    "iteration": 2,
                    "maxIterations": 8,
                    "completionPromise": "DONE",
                    "prompt": "Fix the tests"
                }
            ],
            "counts": {
                "active": 1,
                "completed": 0,
                "capped": 0,
                "totalIterations": 2
            }
        });

        let dsl = to_openui_lang(&state);
        assert!(dsl.contains("root = Card([header, kpis, table])"));

        let parsed = parse_openui_lang(&dsl, None);
        assert_eq!(parsed.root["$component"], "Card");

        let html = compile_to_html(
            &dsl,
            &RenderOpts {
                title: Some("Ralph Loop".to_string()),
                ..Default::default()
            },
        );
        assert!(html.contains("Ralph Loop"));
        assert!(html.contains("2/8"));
        assert!(html.contains("Fix the tests"));
    }
}
