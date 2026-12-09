// Copyright (c) 2026 VitruvianSoftware
//
// SPDX-License-Identifier: MIT

use serde_json::{json, Value};

pub use vitruvian_openui::*;

pub fn to_openui_lang(state: &Value) -> String {
    let findings = state
        .get("activeFindings")
        .or_else(|| state.get("findings"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let counts = state.get("counts").cloned().unwrap_or_else(|| json!({}));
    let critical = counts.get("critical").and_then(|v| v.as_i64()).unwrap_or(0);
    let high = counts.get("high").and_then(|v| v.as_i64()).unwrap_or(0);
    let medium = counts.get("medium").and_then(|v| v.as_i64()).unwrap_or(0);
    let suppressed = state
        .get("suppressedCount")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let total_active = findings.len();

    let severities: Vec<String> = findings
        .iter()
        .map(|f| {
            openui_str(
                &f.get("severity")
                    .and_then(|v| v.as_str())
                    .unwrap_or("medium")
                    .to_ascii_uppercase(),
            )
        })
        .collect();
    let rules: Vec<String> = findings
        .iter()
        .map(|f| openui_str(f.get("ruleId").and_then(|v| v.as_str()).unwrap_or("")))
        .collect();
    let cwes: Vec<String> = findings
        .iter()
        .map(|f| openui_str(f.get("cwe").and_then(|v| v.as_str()).unwrap_or("")))
        .collect();
    let locations: Vec<String> = findings
        .iter()
        .map(|f| {
            let fp = f
                .get("filePath")
                .and_then(|v| v.as_str())
                .unwrap_or("<inline>");
            let line = f.get("line").and_then(|v| v.as_i64()).unwrap_or(1);
            openui_str(&format!("{fp}:{line}"))
        })
        .collect();
    let messages: Vec<String> = findings
        .iter()
        .map(|f| openui_str(f.get("message").and_then(|v| v.as_str()).unwrap_or("")))
        .collect();

    let badge_text = if critical > 0 {
        format!("{critical} critical")
    } else if total_active > 0 {
        format!("{total_active} finding(s)")
    } else {
        "clean".to_string()
    };
    let badge_tone = if critical > 0 {
        "danger"
    } else if total_active > 0 {
        "warning"
    } else {
        "success"
    };

    let header = call(
        "Header",
        &[
            openui_str("Security Guidance"),
            openui_str("PreToolUse & Pre-commit Scanner"),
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
                        openui_str("Critical"),
                        critical.to_string(),
                        openui_str("Secrets & RCE"),
                        openui_str(if critical > 0 { "danger" } else { "success" }),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("High"),
                        high.to_string(),
                        openui_str("XSS / SQLi / Eval"),
                        openui_str(if high > 0 { "warning" } else { "neutral" }),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Medium"),
                        medium.to_string(),
                        openui_str("Traversal / Exec"),
                        openui_str("neutral"),
                    ],
                ),
                call(
                    "Kpi",
                    &[
                        openui_str("Suppressed"),
                        suppressed.to_string(),
                        openui_str("Acknowledged"),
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
                call("Col", &[openui_str("Severity"), list(&severities)]),
                call(
                    "Col",
                    &[openui_str("Rule"), list(&rules), openui_str("mono")],
                ),
                call("Col", &[openui_str("CWE"), list(&cwes), openui_str("mono")]),
                call(
                    "Col",
                    &[openui_str("Location"), list(&locations), openui_str("mono")],
                ),
                call("Col", &[openui_str("Finding"), list(&messages)]),
            ]),
            openui_str("No active security findings."),
        ],
    );

    [
        "# security-guidance state as OpenUI Lang v0.5".to_string(),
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
    fn to_openui_lang_serialises_security_findings_and_compiles_to_html() {
        let state = json!({
            "activeFindings": [
                {
                    "id": "aws-access-key:src/cfg.js:4",
                    "ruleId": "aws-access-key",
                    "severity": "critical",
                    "cwe": "CWE-798",
                    "filePath": "src/cfg.js",
                    "line": 4,
                    "message": "Hardcoded AWS Access Key ID detected."
                }
            ],
            "counts": { "critical": 1, "high": 0, "medium": 0, "low": 0 },
            "suppressedCount": 2
        });

        let dsl = to_openui_lang(&state);
        assert!(dsl.contains("root = Card([header, kpis, table])"));

        let parsed = parse_openui_lang(&dsl, None);
        assert_eq!(parsed.root["$component"], "Card");

        let html = compile_to_html(
            &dsl,
            &RenderOpts {
                title: Some("Security Guidance".to_string()),
                ..Default::default()
            },
        );
        assert!(html.contains("Security Guidance"));
        assert!(html.contains("aws-access-key"));
        assert!(html.contains("CWE-798"));
    }
}
