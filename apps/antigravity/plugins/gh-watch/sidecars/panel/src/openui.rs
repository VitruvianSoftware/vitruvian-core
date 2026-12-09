// Copyright (c) 2026 VitruvianSoftware
//
// SPDX-License-Identifier: MIT

use serde_json::{json, Value};

pub use vitruvian_openui::tailwind::*;

fn failing_count(watch: &Value) -> i64 {
    if let Some(arr) = watch.get("failing").and_then(|v| v.as_array()) {
        return arr.len() as i64;
    }
    if let Some(arr) = watch.get("failingChecks").and_then(|v| v.as_array()) {
        return arr.len() as i64;
    }
    as_num(watch.get("counts").and_then(|c| c.get("fail")))
}

fn watch_status(watch: &Value) -> String {
    if is_truthy(watch.get("closed")) {
        let state = watch
            .get("prState")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_uppercase();
        return if state == "MERGED" {
            "✓ merged".to_string()
        } else {
            "closed".to_string()
        };
    }
    if is_truthy(watch.get("lastError")) {
        return "✗ unreadable".to_string();
    }
    let failing = failing_count(watch);
    if failing > 0 {
        return format!("✗ {failing} failing");
    }
    if is_truthy(watch.get("conflicting")) {
        return "✗ conflict".to_string();
    }
    if is_truthy(watch.get("queued")) {
        let at = as_num(watch.get("queuePosition"));
        return if at > 0 {
            format!("• queued #{at}")
        } else {
            "• queued".to_string()
        };
    }
    if as_num(watch.get("counts").and_then(|c| c.get("pending"))) > 0 {
        return "• running".to_string();
    }
    if is_truthy(watch.get("isDraft")) {
        return "draft".to_string();
    }
    if !is_truthy(watch.get("counts")) {
        return "• not read yet".to_string();
    }
    "✓ green".to_string()
}

fn watch_checks(watch: &Value) -> String {
    let Some(c) = watch.get("counts").filter(|v| is_truthy(Some(*v))) else {
        return String::new();
    };
    format!(
        "{} ok · {} red · {} running",
        as_num(c.get("pass")),
        as_num(c.get("fail")),
        as_num(c.get("pending"))
    )
}

pub fn to_openui_lang(state: Option<&Value>) -> String {
    let empty = json!({});
    let s = match state {
        Some(v) if v.is_object() => v,
        _ => &empty,
    };
    let mut watches: Vec<&Value> = s
        .get("watches")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter(|w| w.is_object()).collect())
        .unwrap_or_default();

    watches.sort_by(|a, b| {
        let a_closed = is_truthy(a.get("closed"));
        let b_closed = is_truthy(b.get("closed"));
        if a_closed == b_closed {
            let a_at = as_num(a.get("addedAt"));
            let b_at = as_num(b.get("addedAt"));
            b_at.cmp(&a_at)
        } else if a_closed {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Less
        }
    });

    let open: Vec<&&Value> = watches
        .iter()
        .filter(|w| !is_truthy(w.get("closed")))
        .collect();
    let failing = open.iter().filter(|w| failing_count(w) > 0).count();
    let running = open
        .iter()
        .filter(|w| as_num(w.get("counts").and_then(|c| c.get("pending"))) > 0)
        .count();
    let queued = open.iter().filter(|w| is_truthy(w.get("queued"))).count();
    let flaky: Vec<&Value> = s
        .get("flaky")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter(|f| f.is_object()).collect())
        .unwrap_or_default();
    let pace = s.get("pace").filter(|v| v.is_object()).unwrap_or(&empty);
    let reviews = s
        .get("lists")
        .and_then(|l| l.get("reviews"))
        .and_then(|r| r.get("items"))
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);

    let (header_status, header_tone) = if failing > 0 {
        (format!("{failing} failing"), "danger")
    } else if running > 0 {
        (format!("{running} running"), "info")
    } else if !open.is_empty() {
        ("all green".to_string(), "success")
    } else {
        ("idle".to_string(), "neutral")
    };

    let flaky_top = if let Some(first) = flaky.first() {
        let name = first.get("name").and_then(|v| v.as_str()).unwrap_or("?");
        let count = as_num(first.get("count"));
        format!("top: {name} ×{count}")
    } else {
        "none recorded".to_string()
    };

    let interval = pace.get("intervalSeconds").and_then(|v| v.as_f64());
    let pace_value = match interval {
        Some(n) if n.is_finite() && n > 0.0 => {
            if n.fract() == 0.0 {
                format!("{}s", n as i64)
            } else {
                format!("{n}s")
            }
        }
        _ => "—".to_string(),
    };
    let mut pace_parts = Vec::new();
    if let Some(m) = pace
        .get("mode")
        .and_then(|v| v.as_str())
        .filter(|x| !x.is_empty())
    {
        pace_parts.push(m);
    }
    if let Some(r) = pace
        .get("reason")
        .and_then(|v| v.as_str())
        .filter(|x| !x.is_empty())
    {
        pace_parts.push(r);
    }
    let pace_note = pace_parts.join(" · ");

    let kpis = vec![
        call(
            "Kpi",
            &[
                json!("Watched PRs"),
                json!(watches.len()),
                json!(format!(
                    "{} open · {queued} queued · {reviews} to review",
                    open.len()
                )),
                json!("info"),
            ],
        ),
        call(
            "Kpi",
            &[
                json!("Failing"),
                json!(failing),
                json!(if failing > 0 {
                    "PRs with red checks"
                } else {
                    "nothing red"
                }),
                json!(if failing > 0 { "danger" } else { "success" }),
            ],
        ),
        call(
            "Kpi",
            &[
                json!("Flaky checks"),
                json!(flaky.len()),
                json!(flaky_top),
                json!(if !flaky.is_empty() {
                    "warning"
                } else {
                    "neutral"
                }),
            ],
        ),
        call(
            "Kpi",
            &[
                json!("Pace"),
                json!(pace_value),
                json!(pace_note),
                json!(
                    if pace.get("mode").and_then(|v| v.as_str()) == Some("fast") {
                        "info"
                    } else {
                        "neutral"
                    }
                ),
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

    let pr_labels: Vec<Value> = watches
        .iter()
        .map(|w| {
            let repo = w.get("repo").and_then(|v| v.as_str()).unwrap_or("");
            if !repo.is_empty() && w.get("number").is_some() && !w["number"].is_null() {
                let num_str = match &w["number"] {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                Value::String(format!("{repo}#{num_str}"))
            } else {
                let key = w.get("key").and_then(|v| v.as_str()).unwrap_or("?");
                Value::String(key.to_string())
            }
        })
        .collect();
    let titles: Vec<Value> = watches
        .iter()
        .map(|w| {
            Value::String(
                w.get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            )
        })
        .collect();
    let statuses: Vec<Value> = watches
        .iter()
        .map(|w| Value::String(watch_status(w)))
        .collect();
    let checks: Vec<Value> = watches
        .iter()
        .map(|w| Value::String(watch_checks(w)))
        .collect();

    let columns = vec![
        column("PR", &pr_labels),
        column("Title", &titles),
        column("Status", &statuses),
        column("Checks", &checks),
    ];

    let version = match s.get("version") {
        Some(Value::String(v)) if !v.is_empty() => format!("v{v}"),
        Some(Value::Number(n)) => format!("v{n}"),
        _ => String::new(),
    };

    let header_str = call(
        "Header",
        &[
            json!("GH Watch"),
            json!(version),
            json!(header_status),
            json!(header_tone),
        ],
    );
    let grid_str = format!("Grid(4, {})", list(&kpis, "  "));
    let table_str = format!("Table({})", list(&columns, "  "));

    format!(
        "# gh-watch state as OpenUI Lang v0.5\nroot = Card([\n  {header_str},\n  {grid_str},\n  {table_str}\n])\n"
    )
}
