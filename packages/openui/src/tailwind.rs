// Copyright (c) 2026 VitruvianSoftware
//
// SPDX-License-Identifier: MIT

//! Tailwind utility-class HTML renderer and Antigravity embed compiler for
//! OpenUI Lang v0.5, built on the shared parser and helpers in [`crate`].

use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedOpenUI {
    pub root: Value,
    pub bindings: HashMap<String, Value>,
    pub order: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub dsl_source: Option<String>,
    pub include_dsl_tab: bool,
    pub id_prefix: String,
    pub title: String,
    pub footer: String,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            dsl_source: None,
            include_dsl_tab: true,
            id_prefix: "openui".to_string(),
            title: "OpenUI Dashboard".to_string(),
            footer: String::new(),
        }
    }
}

pub fn escape_html(val: &Value) -> String {
    escape_html_str(&crate::val_to_str(Some(val)))
}

pub fn escape_html_str(s: &str) -> String {
    crate::escape_html(s)
}

pub fn openui_literal(val: &Value) -> String {
    crate::openui_literal(val)
}

pub fn openui_f64(val: f64) -> String {
    crate::openui_f64(val)
}

pub fn resolve_data_path(context: &Value, path_str: &str) -> Option<Value> {
    crate::resolve_data_path(context, path_str)
}

pub fn as_num(val: Option<&Value>) -> i64 {
    crate::as_num(val)
}

pub fn is_truthy(val: Option<&Value>) -> bool {
    crate::is_truthy(val)
}

pub fn call(name: &str, args: &[Value]) -> String {
    let inner = args
        .iter()
        .map(openui_literal)
        .collect::<Vec<_>>()
        .join(", ");
    format!("{name}({inner})")
}

pub fn list(items: &[String], indent: &str) -> String {
    if items.is_empty() {
        "[]".to_string()
    } else {
        let joined = items
            .iter()
            .map(|item| format!("{indent}  {item}"))
            .collect::<Vec<_>>()
            .join(",\n");
        format!("[\n{joined}\n{indent}]")
    }
}

pub fn parse_openui_lang(source: &str, data: &Value) -> ParsedOpenUI {
    let (raw_bindings, order) = crate::parse_statements(source);
    let ctx = crate::build_data_context(data);
    let mut resolved = HashMap::with_capacity(raw_bindings.len());
    for key in &order {
        if let Some(expr) = raw_bindings.get(key) {
            let mut seen = HashSet::new();
            seen.insert(key.clone());
            let val = crate::resolve_node(expr, &raw_bindings, &ctx, &seen, false);
            resolved.insert(key.clone(), val);
        }
    }
    let root = resolved.get("root").cloned().unwrap_or(Value::Null);
    ParsedOpenUI {
        root,
        bindings: resolved,
        order,
    }
}

struct ToneClasses {
    text: &'static str,
    bg: &'static str,
    border: &'static str,
    bar: &'static str,
}

fn tone_classes(tone: &str) -> ToneClasses {
    match tone.to_ascii_lowercase().as_str() {
        "success" | "good" | "green" => ToneClasses {
            text: "text-emerald-500",
            bg: "bg-emerald-500/15",
            border: "border-emerald-500/30",
            bar: "bg-emerald-500",
        },
        "warning" | "warn" | "amber" | "wait" => ToneClasses {
            text: "text-amber-500",
            bg: "bg-amber-500/15",
            border: "border-amber-500/30",
            bar: "bg-amber-500",
        },
        "danger" | "error" | "bad" | "red" => ToneClasses {
            text: "text-rose-500",
            bg: "bg-rose-500/15",
            border: "border-rose-500/30",
            bar: "bg-rose-500",
        },
        "info" | "blue" | "run" => ToneClasses {
            text: "text-blue-500",
            bg: "bg-blue-500/15",
            border: "border-blue-500/30",
            bar: "bg-blue-500",
        },
        "purple" => ToneClasses {
            text: "text-purple-500",
            bg: "bg-purple-500/15",
            border: "border-purple-500/30",
            bar: "bg-purple-500",
        },
        _ => ToneClasses {
            text: "text-[var(--foreground)]",
            bg: "bg-[var(--background)]",
            border: "border-[var(--border)]",
            bar: "bg-blue-500",
        },
    }
}

pub fn render_node_to_html(node: &Value, opts: &RenderOptions) -> String {
    match node {
        Value::Null => String::new(),
        Value::String(_) | Value::Number(_) | Value::Bool(_) => {
            format!(
                "<span class=\"text-xs text-[var(--foreground)]\">{}</span>",
                escape_html(node)
            )
        }
        Value::Array(arr) => arr
            .iter()
            .map(|c| render_node_to_html(c, opts))
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(obj) => {
            let Some(name) = obj.get("$component").and_then(|v| v.as_str()) else {
                return String::new();
            };
            let args = obj
                .get("args")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let prefix = if opts.id_prefix.is_empty() {
                "openui"
            } else {
                opts.id_prefix.as_str()
            };

            match name {
                "Card" => {
                    let children = args
                        .first()
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_else(|| args.clone());
                    let inner = children
                        .iter()
                        .map(|c| render_node_to_html(c, opts))
                        .collect::<Vec<_>>()
                        .join("\n");
                    format!(
                        "<div class=\"bg-[var(--card)] text-[var(--foreground)] border border-[var(--border)] rounded-xl p-4 shadow-sm space-y-3\" data-openui-component=\"Card\">\n        {inner}\n      </div>"
                    )
                }
                "Header" => {
                    let title = args.first().unwrap_or(&Value::Null);
                    let subtitle = args.get(1).unwrap_or(&Value::Null);
                    let status_text = args.get(2).unwrap_or(&Value::Null);
                    let status_tone = args.get(3).and_then(|v| v.as_str()).unwrap_or("success");
                    let tone = tone_classes(status_tone);
                    let status_str = escape_html(status_text);
                    let badge_html = if !status_str.is_empty() {
                        format!(
                            "<span class=\"px-2.5 py-1 rounded-full text-xs font-medium {} {} border {}\">{}</span>",
                            tone.bg, tone.text, tone.border, status_str
                        )
                    } else {
                        String::new()
                    };
                    let sub_str = escape_html(subtitle);
                    let sub_html = if !sub_str.is_empty() {
                        format!(
                            "<span class=\"px-2 py-0.5 rounded-md bg-[var(--background)] border border-[var(--border)] font-mono text-xs text-[var(--muted-foreground)]\">{}</span>",
                            sub_str
                        )
                    } else {
                        String::new()
                    };
                    format!(
                        "<div class=\"flex flex-wrap items-center justify-between gap-2 pb-2.5 border-b border-[var(--border)]\" data-openui-component=\"Header\">\n        <div class=\"flex items-center gap-2.5\">\n          <span class=\"relative flex h-2.5 w-2.5\">\n            <span class=\"animate-ping absolute inline-flex h-full w-full rounded-full bg-emerald-400 opacity-75\"></span>\n            <span class=\"relative inline-flex rounded-full h-2.5 w-2.5 {}\"></span>\n          </span>\n          <div>\n            <div class=\"flex items-center gap-2\">\n              <h2 class=\"font-semibold text-sm text-[var(--foreground)]\">{}</h2>\n              {}\n            </div>\n          </div>\n        </div>\n        <div class=\"flex items-center gap-2\">\n          {}\n        </div>\n      </div>",
                        tone.bar,
                        escape_html(title),
                        sub_html,
                        badge_html
                    )
                }
                "Grid" => {
                    let cols = args.first().and_then(|v| v.as_i64()).unwrap_or(4);
                    let children = args
                        .get(1)
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_else(|| args.iter().skip(1).cloned().collect());
                    let grid_cols_cls = match cols {
                        2 => "grid-cols-1 sm:grid-cols-2",
                        3 => "grid-cols-1 sm:grid-cols-3",
                        _ => "grid-cols-2 sm:grid-cols-4",
                    };
                    let inner = children
                        .iter()
                        .map(|c| render_node_to_html(c, opts))
                        .collect::<Vec<_>>()
                        .join("\n");
                    format!(
                        "<div class=\"grid {grid_cols_cls} gap-2.5\" data-openui-component=\"Grid\">\n        {inner}\n      </div>"
                    )
                }
                "Kpi" => {
                    let label = args.first().unwrap_or(&Value::Null);
                    let value = args.get(1).unwrap_or(&Value::Null);
                    let subtext = args.get(2).unwrap_or(&Value::Null);
                    let tone_name = args.get(3).and_then(|v| v.as_str()).unwrap_or("neutral");
                    let tone = tone_classes(tone_name);
                    let sub_str = escape_html(subtext);
                    let sub_html = if !sub_str.is_empty() {
                        format!(
                            "<div class=\"text-xs text-[var(--muted-foreground)]\">{}</div>",
                            sub_str
                        )
                    } else {
                        String::new()
                    };
                    let bar_html = if let Some(pct) = args.get(4).and_then(|v| v.as_f64()) {
                        let clamped = pct.clamp(0.0, 100.0);
                        format!(
                            "<div class=\"w-full bg-[var(--border)] h-1.5 rounded-full mt-1 overflow-hidden\"><div class=\"{} h-full rounded-full\" style=\"width: {}%\"></div></div>",
                            tone.bar, clamped
                        )
                    } else {
                        String::new()
                    };
                    format!(
                        "<div class=\"bg-[var(--background)] border border-[var(--border)] rounded-lg p-2.5 space-y-0.5\" data-openui-component=\"Kpi\">\n        <div class=\"text-xs text-[var(--muted-foreground)]\">{}</div>\n        <div class=\"text-sm font-bold {}\">{}</div>\n        {}\n        {}\n      </div>",
                        escape_html(label),
                        tone.text,
                        escape_html(value),
                        sub_html,
                        bar_html
                    )
                }
                "Table" => {
                    let raw_cols = args
                        .first()
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_else(|| args.clone());
                    let cols: Vec<&Value> = raw_cols
                        .iter()
                        .filter(|c| c.get("$component").and_then(|v| v.as_str()) == Some("Col"))
                        .collect();
                    let headers: Vec<String> = cols
                        .iter()
                        .map(|c| {
                            c.get("args")
                                .and_then(|a| a.as_array())
                                .and_then(|a| a.first())
                                .map(escape_html)
                                .unwrap_or_default()
                        })
                        .collect();
                    let col_arrays: Vec<Vec<Value>> = cols
                        .iter()
                        .map(|c| {
                            let second = c
                                .get("args")
                                .and_then(|a| a.as_array())
                                .and_then(|a| a.get(1));
                            match second {
                                Some(Value::Array(arr)) => arr.clone(),
                                Some(other) => vec![other.clone()],
                                None => vec![Value::String(String::new())],
                            }
                        })
                        .collect();
                    let row_count = col_arrays.iter().map(|a| a.len()).max().unwrap_or(0);
                    let th_html = headers
                        .iter()
                        .map(|h| {
                            format!(
                                "<th class=\"py-2 px-3 font-medium text-xs text-[var(--muted-foreground)]\">{h}</th>"
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("");
                    let mut rows_html = Vec::new();
                    for r in 0..row_count {
                        let tds = col_arrays
                            .iter()
                            .enumerate()
                            .map(|(c_idx, arr)| {
                                let cell_val = arr.get(r).unwrap_or(&Value::Null);
                                let cell_raw = crate::val_to_str(Some(cell_val));
                                let lower = cell_raw.to_ascii_lowercase();
                                let tone_match = if cell_raw.starts_with('✓')
                                    || lower.contains("healthy")
                                    || lower.contains("pass")
                                    || lower.contains("synced")
                                {
                                    "text-emerald-500 font-semibold"
                                } else if cell_raw.starts_with('✗')
                                    || lower.contains("fail")
                                    || lower.contains("degraded")
                                {
                                    "text-rose-500 font-semibold"
                                } else if cell_raw.starts_with('•')
                                    || lower.contains("tracked")
                                    || lower.contains("pending")
                                {
                                    "text-amber-500 font-semibold"
                                } else if c_idx == 0 {
                                    "font-medium text-[var(--foreground)]"
                                } else {
                                    "text-[var(--muted-foreground)]"
                                };
                                format!(
                                    "<td class=\"py-2 px-3 text-xs {tone_match}\">{}</td>",
                                    escape_html_str(&cell_raw)
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("");
                        rows_html.push(format!("<tr>{tds}</tr>"));
                    }
                    format!(
                        "<div class=\"bg-[var(--background)] border border-[var(--border)] rounded-lg overflow-x-auto\" data-openui-component=\"Table\">\n        <table class=\"w-full text-left border-collapse text-xs\">\n          <thead>\n            <tr class=\"border-b border-[var(--border)] bg-[var(--card)]\">{th_html}</tr>\n          </thead>\n          <tbody class=\"divide-y divide-[var(--border)]\">\n            {}\n          </tbody>\n        </table>\n      </div>",
                        rows_html.join("\n")
                    )
                }
                "Badge" => {
                    let text = args.first().unwrap_or(&Value::Null);
                    let tone_name = args.get(1).and_then(|v| v.as_str()).unwrap_or("neutral");
                    let tone = tone_classes(tone_name);
                    format!(
                        "<span class=\"inline-flex items-center px-2 py-0.5 rounded-full text-xs font-medium {} {} border {}\" data-openui-component=\"Badge\">{}</span>",
                        tone.bg,
                        tone.text,
                        tone.border,
                        escape_html(text)
                    )
                }
                "TextContent" => {
                    let text = args.first().unwrap_or(&Value::Null);
                    let variant = args.get(1).and_then(|v| v.as_str()).unwrap_or("body");
                    let cls = match variant {
                        "large-heavy" => "text-sm font-bold text-[var(--foreground)]",
                        "muted" => "text-xs text-[var(--muted-foreground)]",
                        _ => "text-xs text-[var(--foreground)]",
                    };
                    format!(
                        "<div class=\"{cls}\" data-openui-component=\"TextContent\">{}</div>",
                        escape_html(text)
                    )
                }
                "CodeBlock" => {
                    let code = args.first().unwrap_or(&Value::Null);
                    let code_str = match code {
                        Value::String(s) => s.trim().to_string(),
                        Value::Null => String::new(),
                        other => other.to_string(),
                    };
                    format!(
                        "<pre class=\"bg-[var(--background)] border border-[var(--border)] rounded-lg p-3 font-mono text-xs overflow-x-auto leading-relaxed text-[var(--foreground)]\" data-openui-component=\"CodeBlock\"><code>{}</code></pre>",
                        escape_html_str(&code_str)
                    )
                }
                _ => {
                    let _ = prefix;
                    let children = args
                        .first()
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_else(|| args.clone());
                    let inner = children
                        .iter()
                        .map(|c| render_node_to_html(c, opts))
                        .collect::<Vec<_>>()
                        .join("\n");
                    format!(
                        "<div class=\"space-y-2\" data-openui-component=\"{}\">\n        {inner}\n      </div>",
                        escape_html_str(name)
                    )
                }
            }
        }
    }
}

pub fn render_openui_fragment(dsl_source: &str, data: &Value, opts: &RenderOptions) -> String {
    let parsed = parse_openui_lang(dsl_source, data);
    let mut render_opts = opts.clone();
    render_opts.dsl_source = Some(dsl_source.to_string());
    let body_html = render_node_to_html(&parsed.root, &render_opts);
    format!(
        "{body_html}\n<script>\nwindow.__openuiSwitchTab = window.__openuiSwitchTab || function(prefix, activeIdx) {{\n  var i = 0;\n  while (true) {{\n    var btn = document.getElementById(prefix + '-tab-btn-' + i);\n    var pane = document.getElementById(prefix + '-tab-pane-' + i);\n    if (!btn || !pane) break;\n    if (i === activeIdx) {{\n      pane.classList.remove('hidden');\n      btn.classList.add('border-blue-500', 'font-semibold', 'text-[var(--foreground)]');\n      btn.classList.remove('border-transparent', 'font-medium', 'text-[var(--muted-foreground)]');\n    }} else {{\n      pane.classList.add('hidden');\n      btn.classList.remove('border-blue-500', 'font-semibold', 'text-[var(--foreground)]');\n      btn.classList.add('border-transparent', 'font-medium', 'text-[var(--muted-foreground)]');\n    }}\n    i++;\n  }}\n}};\n</script>"
    )
}

pub fn compile_to_html(dsl_source: &str, data: &Value, opts: &RenderOptions) -> String {
    let fragment = render_openui_fragment(dsl_source, data, opts);
    let footer_html = if !opts.footer.is_empty() {
        format!(
            "<div class=\"pt-2 border-t border-[var(--border)] text-xs text-[var(--muted-foreground)] flex items-center justify-between\">{}</div>",
            escape_html_str(&opts.footer)
        )
    } else {
        String::new()
    };
    let title = if opts.title.is_empty() {
        "OpenUI Dashboard"
    } else {
        opts.title.as_str()
    };
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"UTF-8\">\n  <title>{}</title>\n  <script src=\"https://www.gstatic.com/antigravity/web/dev/tailwindcss.min.js\"></script>\n</head>\n<body class=\"bg-transparent text-[var(--foreground)] antialiased p-3 text-xs\">\n  {fragment}\n  {footer_html}\n</body>\n</html>\n",
        escape_html_str(title)
    )
}
