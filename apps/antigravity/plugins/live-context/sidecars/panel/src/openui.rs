// Copyright (c) 2026 VitruvianSoftware
//
// SPDX-License-Identifier: MIT

use serde_json::{json, Value};

pub use vitruvian_openui::*;

pub fn to_openui_lang(state: &Value) -> String {
    let settings = state.get("settings").cloned().unwrap_or_else(|| json!({}));
    let snapshot = state.get("snapshot").cloned().unwrap_or_else(|| json!({}));
    let verdicts = state
        .get("verdicts")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mode = settings
        .get("mode")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("log");
    let git = snapshot.get("git").cloned().unwrap_or_else(|| json!({}));
    let github = snapshot.get("github").cloned().unwrap_or_else(|| json!({}));
    let open_prs = github
        .get("openPrs")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    let merged_prs = github
        .get("mergedPrs")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    let pass_count = verdicts
        .iter()
        .filter(|v| v.get("verdict").and_then(|x| x.as_str()) == Some("pass"))
        .count();
    let block_count = verdicts
        .iter()
        .filter(|v| v.get("verdict").and_then(|x| x.as_str()) == Some("block"))
        .count();

    let recent: Vec<&Value> = verdicts.iter().take(25).collect();
    let timestamps: Vec<String> = recent
        .iter()
        .map(|v| openui_str(v.get("ts").and_then(|x| x.as_str()).unwrap_or("")))
        .collect();
    let modes: Vec<String> = recent
        .iter()
        .map(|v| openui_str(v.get("mode").and_then(|x| x.as_str()).unwrap_or("log")))
        .collect();
    let chars_list: Vec<String> = recent
        .iter()
        .map(|v| {
            v.get("chars")
                .and_then(|x| x.as_i64())
                .unwrap_or(0)
                .to_string()
        })
        .collect();
    let verdict_labels: Vec<String> = recent
        .iter()
        .map(|v| openui_str(v.get("verdict").and_then(|x| x.as_str()).unwrap_or("pass")))
        .collect();
    let tails: Vec<String> = recent
        .iter()
        .map(|v| openui_str(v.get("tail").and_then(|x| x.as_str()).unwrap_or("")))
        .collect();

    let branch = git
        .get("branch")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("detached");
    let head_sha = git.get("headSha").and_then(|v| v.as_str()).unwrap_or("—");
    let dirty_count = git.get("dirtyCount").and_then(|v| v.as_i64()).unwrap_or(0);
    let repo = github
        .get("repo")
        .and_then(|v| v.as_str())
        .unwrap_or("repo");

    let header = call(
        "Header",
        &[
            openui_str("Live Context & Response Contract"),
            openui_str(branch),
            openui_str(&format!("mode: {mode}")),
            openui_str(if mode == "enforce" { "warning" } else { "info" }),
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
                        openui_str("Git Branch"),
                        openui_str(branch),
                        openui_str(&format!("{head_sha} · {dirty_count} dirty")),
                        openui_str("info"),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Open PRs"),
                        open_prs.to_string(),
                        openui_str(repo),
                        openui_str("info"),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Recently Merged"),
                        merged_prs.to_string(),
                        openui_str("Last 10 merged PRs"),
                        openui_str("success"),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Contract Verdicts"),
                        format!("\"{pass_count} pass · {block_count} fail\""),
                        openui_str(&format!("Stop hook ({mode})")),
                        openui_str(if block_count > 0 {
                            "warning"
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
                    &[
                        openui_str("Timestamp"),
                        list(&timestamps),
                        openui_str("mono"),
                    ],
                ),
                call(
                    "Col",
                    &[openui_str("Mode"), list(&modes), openui_str("mono")],
                ),
                call(
                    "Col",
                    &[openui_str("Chars"), list(&chars_list), openui_str("number")],
                ),
                call("Col", &[openui_str("Verdict"), list(&verdict_labels)]),
                call(
                    "Col",
                    &[
                        openui_str("Closing Line Tail"),
                        list(&tails),
                        openui_str("mono"),
                    ],
                ),
            ]),
            openui_str("No response shape verdicts logged yet."),
        ],
    );

    [
        "# live-context state as OpenUI Lang v0.5".to_string(),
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
    fn to_openui_lang_serialises_live_context_and_verdicts_into_valid_openui_html() {
        let state = json!({
            "settings": { "mode": "enforce" },
            "snapshot": {
                "git": { "branch": "main", "headSha": "1234567", "dirtyCount": 0 },
                "github": {
                    "repo": "VitruvianSoftware/vitruvian-core",
                    "openPrs": [{ "number": 10, "title": "PR 10" }],
                    "mergedPrs": [{ "number": 9, "title": "PR 9" }]
                }
            },
            "verdicts": [
                {
                    "ts": "2026-04-20T12:00:00Z",
                    "mode": "enforce",
                    "chars": 820,
                    "verdict": "pass",
                    "tail": "All checks green."
                }
            ]
        });

        let dsl = to_openui_lang(&state);
        assert!(dsl.contains("root = Card([header, kpis, table])"));

        let parsed = parse_openui_lang(&dsl, None);
        assert_eq!(parsed.root["$component"], "Card");

        let html = compile_to_html(
            &dsl,
            &RenderOpts {
                title: Some("Live Context".to_string()),
                ..Default::default()
            },
        );
        assert!(html.contains("Live Context &amp; Response Contract"));
        assert!(html.contains("All checks green."));
    }
}
