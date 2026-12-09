// Copyright (c) 2026 VitruvianSoftware
//
// SPDX-License-Identifier: MIT

use crate::{fmt_size, summarise_worktrees, total_cache_kb};
use serde_json::{json, Value};

pub use vitruvian_openui::tailwind::*;

fn pr_status_text(w: &Value) -> String {
    let Some(pr) = w.get("pr").filter(|v| v.is_object()) else {
        return "no PR".to_string();
    };
    let num = pr
        .get("number")
        .and_then(|v| v.as_i64())
        .map(|n| format!("#{n}"))
        .unwrap_or_else(|| "PR".to_string());
    let state = pr
        .get("state")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_uppercase();
    if state == "MERGED" {
        return format!("✓ {num} merged");
    }
    if state == "CLOSED" {
        return format!("{num} closed");
    }
    let Some(c) = pr.get("checks").filter(|v| v.is_object()) else {
        let draft = pr.get("isDraft").and_then(|v| v.as_bool()).unwrap_or(false);
        return format!("{num}{}", if draft { " draft" } else { "" });
    };
    let total = c.get("total").and_then(|v| v.as_i64()).unwrap_or(0);
    if total == 0 {
        let draft = pr.get("isDraft").and_then(|v| v.as_bool()).unwrap_or(false);
        return format!("{num}{}", if draft { " draft" } else { "" });
    }
    let failed = c.get("failed").and_then(|v| v.as_i64()).unwrap_or(0);
    let running = c.get("running").and_then(|v| v.as_i64()).unwrap_or(0);
    let passed = c.get("passed").and_then(|v| v.as_i64()).unwrap_or(0);
    if failed > 0 {
        format!("✗ {num} ({failed} failed)")
    } else if running > 0 {
        format!("• {num} ({passed}/{total})")
    } else {
        format!("✓ {num} ({passed}/{total})")
    }
}

fn disk_text(w: &Value) -> String {
    let tree = fmt_size(w.get("treeKb").and_then(|v| v.as_f64()));
    let caches = w.get("caches").and_then(|v| v.as_array());
    let bazel = match caches {
        Some(arr) if !arr.is_empty() => fmt_size(total_cache_kb(Some(arr))),
        _ => "none".to_string(),
    };
    format!("tree {tree} · bazel {bazel}")
}

fn cleanup_status_text(w: &Value) -> String {
    let cleanup = w.get("cleanup").and_then(|v| v.as_str()).unwrap_or("");
    let note = w.get("note").and_then(|v| v.as_str()).unwrap_or("");
    let suffix = if note.is_empty() {
        String::new()
    } else {
        format!(": {note}")
    };
    match cleanup {
        "ready" => "✓ ready to clean".to_string(),
        "blocked" => format!("✗ blocked{suffix}"),
        "running" => "• cleaning up…".to_string(),
        "done" => format!("✓ cleaned{suffix}"),
        "failed" => format!("✗ failed{suffix}"),
        _ => {
            if !note.is_empty() {
                format!("• {note}")
            } else {
                "active".to_string()
            }
        }
    }
}

pub fn to_openui_lang(state: Option<&Value>) -> String {
    let empty = json!({});
    let s = match state {
        Some(v) if v.is_object() => v,
        _ => &empty,
    };
    let worktrees_arr = s
        .get("worktrees")
        .and_then(|v| v.as_array())
        .map(|v| v.as_slice());
    let summary = summarise_worktrees(worktrees_arr);
    let items = summary["items"].as_array().cloned().unwrap_or_default();

    let total = summary["total"].as_i64().unwrap_or(0);
    let linked = summary["linked"].as_i64().unwrap_or(0);
    let ready_count = summary["readyCount"].as_i64().unwrap_or(0);
    let failing_prs = summary["failingPrs"].as_i64().unwrap_or(0);
    let merged_prs = summary["mergedPrs"].as_i64().unwrap_or(0);
    let total_tree_kb = summary["totalTreeKb"].as_f64().unwrap_or(0.0);
    let total_bazel_kb = summary["totalBazelKb"].as_f64().unwrap_or(0.0);
    let reclaimable_kb = summary["reclaimableKb"].as_f64().unwrap_or(0.0);

    let (header_status, header_tone) = if ready_count > 0 {
        (format!("{ready_count} ready to clean"), "success")
    } else if failing_prs > 0 {
        (format!("{failing_prs} failing"), "danger")
    } else if total > 0 {
        (format!("{total} tracked"), "info")
    } else {
        ("idle".to_string(), "neutral")
    };

    let kpis = vec![
        call(
            "Kpi",
            &[
                json!("Worktrees"),
                json!(total),
                json!(format!("{linked} linked · {merged_prs} merged")),
                json!("info"),
            ],
        ),
        call(
            "Kpi",
            &[
                json!("Ready to Clean"),
                json!(ready_count),
                json!(if ready_count > 0 {
                    format!("{} reclaimable", fmt_size(Some(reclaimable_kb)))
                } else {
                    "none ready".to_string()
                }),
                json!(if ready_count > 0 {
                    "success"
                } else {
                    "neutral"
                }),
            ],
        ),
        call(
            "Kpi",
            &[
                json!("Worktree Disk"),
                json!(fmt_size(Some(total_tree_kb))),
                json!("active checkouts"),
                json!("info"),
            ],
        ),
        call(
            "Kpi",
            &[
                json!("Bazel Disk"),
                json!(fmt_size(Some(total_bazel_kb))),
                json!("isolated output bases"),
                json!(if total_bazel_kb > 0.0 {
                    "warning"
                } else {
                    "neutral"
                }),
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

    let branches: Vec<Value> = items
        .iter()
        .map(|w| {
            Value::String(
                w.get("branch")
                    .or_else(|| w.get("root"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("?")
                    .to_string(),
            )
        })
        .collect();
    let prs: Vec<Value> = items
        .iter()
        .map(|w| Value::String(pr_status_text(w)))
        .collect();
    let disks: Vec<Value> = items.iter().map(|w| Value::String(disk_text(w))).collect();
    let cleanups: Vec<Value> = items
        .iter()
        .map(|w| Value::String(cleanup_status_text(w)))
        .collect();

    let columns = vec![
        column("Branch", &branches),
        column("PR", &prs),
        column("Disk", &disks),
        column("Cleanup", &cleanups),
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
            json!("Worktree Band"),
            json!(version),
            json!(header_status),
            json!(header_tone),
        ],
    );
    let grid_str = format!("Grid(4, {})", list(&kpis, "  "));
    let table_str = format!("Table({})", list(&columns, "  "));

    format!(
        "# worktree-band state as OpenUI Lang v0.5\nroot = Card([\n  {header_str},\n  {grid_str},\n  {table_str}\n])\n"
    )
}
