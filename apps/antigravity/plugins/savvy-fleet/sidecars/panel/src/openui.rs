// Copyright (c) 2026 VitruvianSoftware
//
// SPDX-License-Identifier: MIT

use serde_json::{json, Value};

pub use vitruvian_openui::tailwind::*;

fn format_agent_status(agent: &Value) -> &'static str {
    let status = agent
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("running")
        .to_ascii_lowercase();
    match status.as_str() {
        "done" | "completed" => "✓ done",
        "failed" | "error" => "✗ failed",
        "planned" => "• planned",
        _ => "• running",
    }
}

pub fn to_openui_lang(state: Option<&Value>) -> String {
    let empty = json!({});
    let s = match state {
        Some(v) if v.is_object() => v,
        _ => &empty,
    };
    let flow = s.get("flow").filter(|v| v.is_object()).unwrap_or(&empty);
    let subagents: Vec<&Value> = s
        .get("subagents")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter(|a| a.is_object()).collect())
        .unwrap_or_default();
    let planned: Vec<&Value> = s
        .get("planned")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter(|p| p.is_object()).collect())
        .unwrap_or_default();

    let running = subagents
        .iter()
        .filter(|a| {
            a.get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("running")
                == "running"
        })
        .count();
    let failed = subagents
        .iter()
        .filter(|a| a.get("status").and_then(|v| v.as_str()).unwrap_or("") == "failed")
        .count();
    let done_count = subagents
        .iter()
        .filter(|a| a.get("status").and_then(|v| v.as_str()).unwrap_or("") == "done")
        .count();

    let phase = flow.get("phase").and_then(|v| v.as_str()).unwrap_or("plan");
    let is_finished = flow
        .get("isFinished")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let tool_calls = s.get("toolCalls").and_then(|v| v.as_i64()).unwrap_or(0);
    let total_steps = s.get("totalSteps").and_then(|v| v.as_i64()).unwrap_or(0);
    let formatted_cost = s
        .get("totals")
        .and_then(|t| t.get("formattedCost"))
        .and_then(|v| v.as_str())
        .unwrap_or("$0.00");
    let formatted_tokens = s
        .get("totals")
        .and_then(|t| t.get("formattedTokens"))
        .and_then(|v| v.as_str())
        .unwrap_or("0");

    let (header_status, header_tone) = if failed > 0 {
        (format!("{failed} failed"), "danger")
    } else if running > 0 {
        (format!("{running} running"), "info")
    } else if is_finished || (!subagents.is_empty() && planned.is_empty()) {
        ("complete".to_string(), "success")
    } else {
        ("idle".to_string(), "neutral")
    };

    let mut names = Vec::new();
    let mut tiers = Vec::new();
    let mut roles = Vec::new();
    let mut statuses = Vec::new();

    for a in &subagents {
        names.push(Value::String(
            a.get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("self")
                .to_string(),
        ));
        tiers.push(Value::String(
            a.get("tier")
                .and_then(|v| v.as_str())
                .unwrap_or("other")
                .to_string(),
        ));
        roles.push(Value::String(
            a.get("role")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        ));
        statuses.push(Value::String(format_agent_status(a).to_string()));
    }
    for p in &planned {
        names.push(Value::String(
            p.get("specialist")
                .and_then(|v| v.as_str())
                .unwrap_or("planned")
                .to_string(),
        ));
        tiers.push(Value::String(
            p.get("tier")
                .and_then(|v| v.as_str())
                .unwrap_or("medium")
                .to_string(),
        ));
        roles.push(Value::String(
            p.get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        ));
        statuses.push(Value::String("• planned".to_string()));
    }

    let flow_title = flow
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("savvy-flow");
    let kpis = vec![
        call(
            "Kpi",
            &[
                json!("Phase"),
                json!(if is_finished { "close" } else { phase }),
                json!(flow_title),
                json!(if is_finished { "success" } else { "purple" }),
            ],
        ),
        call(
            "Kpi",
            &[
                json!("Subagents"),
                json!(subagents.len()),
                json!(format!(
                    "{running} running · {done_count} done · {} planned",
                    planned.len()
                )),
                json!(if running > 0 { "info" } else { "neutral" }),
            ],
        ),
        call(
            "Kpi",
            &[
                json!("Tool Calls"),
                json!(tool_calls),
                json!(format!("{total_steps} transcript steps")),
                json!(if tool_calls > 0 { "success" } else { "neutral" }),
            ],
        ),
        call(
            "Kpi",
            &[
                json!("Est. Cost"),
                json!(formatted_cost),
                json!(format!("{formatted_tokens} tokens")),
                json!("info"),
            ],
        ),
    ];

    let column = |title: &str, cells: &[Value]| -> String {
        let lit_cells: Vec<String> = cells.iter().map(openui_literal).collect();
        format!(
            "Col({}, {})",
            openui_literal(&Value::String(title.to_string())),
            list(&lit_cells, "    ")
        )
    };
    let columns = vec![
        column("Subagent", &names),
        column("Tier", &tiers),
        column("Role", &roles),
        column("Status", &statuses),
    ];

    let version = s
        .get("version")
        .and_then(|v| v.as_str())
        .filter(|v| !v.is_empty())
        .map(|v| format!("v{v}"))
        .unwrap_or_default();

    let header_str = call(
        "Header",
        &[
            json!("Savvy Fleet"),
            json!(version),
            json!(header_status),
            json!(header_tone),
        ],
    );
    let grid_str = format!("Grid(4, {})", list(&kpis, "  "));
    let table_str = format!("Table({})", list(&columns, "  "));

    format!(
        "# savvy-fleet state as OpenUI Lang v0.5\nroot = Card([\n  {header_str},\n  {grid_str},\n  {table_str}\n])\n"
    )
}
