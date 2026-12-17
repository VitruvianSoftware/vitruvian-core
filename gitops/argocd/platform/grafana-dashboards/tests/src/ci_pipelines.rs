// Copyright (c) 2026 VitruvianSoftware
// SPDX-License-Identifier: MIT

//! CI pipelines dashboard validator (`ci_pipelines_test.py` port).
//!
//! Ensures `ci-pipelines.json` excludes `cicd-telemetry smoke.*` runs from every query and
//! template variable, uses `max_over_time` instead of `rate()`/`increase()` on sparse CI
//! counters, avoids filtering job/step/queue spans by `$workflow`, groups run p95 histograms
//! by `cicd_pipeline_name`, and keeps the 5% experiment failure-rate threshold line.
//!
//! The collector writes two metric sets. `cicd_*` carries the workflow or job name
//! (`cicd_pipeline_name`); `cicd_pool_*` is the compact set the "Queue targets" row reads,
//! with the runner type (`ci_runner`) on jobs and the workflow (`ci_workflow`) on runs. A
//! matcher on a label a set does not carry matches nothing, and the panel is silently empty,
//! so each selector is checked against the set it reads.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::{find_dashboards_dir, load_json_file, py_repr};

pub const EXCLUDE: &str = "cicd_pipeline_name!~\"cicd-telemetry smoke.*\"";

/// The same exclusion in the pool set, where a run's workflow is `ci_workflow`.
pub const POOL_EXCLUDE: &str = "ci_workflow!~\"cicd-telemetry smoke.*\"";

/// One `metric{matchers}` of a PromQL expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selector {
    pub metric: String,
    /// The text between the braces; empty for a metric written without any.
    pub matchers: String,
}

impl Selector {
    pub fn is_pool(&self) -> bool {
        self.metric.starts_with("cicd_pool_")
    }

    /// The matchers, one per label, with blanks around them removed.
    pub fn matcher_list(&self) -> Vec<String> {
        let mut out = Vec::new();
        let (mut cur, mut quoted, mut escaped) = (String::new(), false, false);
        for c in self.matchers.chars() {
            if quoted {
                cur.push(c);
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    quoted = false;
                }
            } else if c == '"' {
                quoted = true;
                cur.push(c);
            } else if c == ',' {
                out.push(cur.trim().to_string());
                cur.clear();
            } else {
                cur.push(c);
            }
        }
        if !cur.trim().is_empty() {
            out.push(cur.trim().to_string());
        }
        out
    }

    pub fn has(&self, matcher: &str) -> bool {
        self.matcher_list().iter().any(|m| m == matcher)
    }

    /// Whether any matcher is on this label, whatever it asks.
    pub fn names(&self, label: &str) -> bool {
        self.matcher_list().iter().any(|m| {
            m.strip_prefix(label)
                .is_some_and(|rest| rest.starts_with(['=', '!']))
        })
    }
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Every selector on one of the collector's metrics (`cicd_…`) in `expr`. A label of the
/// same prefix, as in `sum by (cicd_pipeline_name)`, is not a metric: it is told apart by
/// what follows it and by its ending.
pub fn cicd_selectors(expr: &str) -> Vec<Selector> {
    let chars: Vec<char> = expr.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut quoted = false;
    while i < chars.len() {
        let c = chars[i];
        if quoted {
            if c == '\\' {
                i += 1;
            } else if c == '"' {
                quoted = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            quoted = true;
            i += 1;
            continue;
        }
        let starts_word = i == 0 || !is_ident(chars[i - 1]);
        if !(starts_word && chars[i..].starts_with(&['c', 'i', 'c', 'd', '_'])) {
            i += 1;
            continue;
        }
        let mut end = i;
        while end < chars.len() && is_ident(chars[end]) {
            end += 1;
        }
        let metric: String = chars[i..end].iter().collect();
        if chars.get(end) == Some(&'{') {
            let (mut j, mut q) = (end + 1, false);
            while j < chars.len() && (q || chars[j] != '}') {
                if q && chars[j] == '\\' {
                    j += 1;
                } else if chars[j] == '"' {
                    q = !q;
                }
                j += 1;
            }
            let matchers: String = chars[end + 1..j.min(chars.len())].iter().collect();
            out.push(Selector { metric, matchers });
            i = j + 1;
        } else {
            let a_metric = ["_total", "_bucket", "_sum", "_count"]
                .iter()
                .any(|suffix| metric.ends_with(suffix));
            if a_metric {
                out.push(Selector {
                    metric,
                    matchers: String::new(),
                });
            }
            i = end;
        }
    }
    out
}

/// What is wrong with one selector, as the tail of a failure line; empty when nothing is.
fn selector_problems(sel: &Selector) -> Vec<&'static str> {
    let mut out = Vec::new();
    if !sel.is_pool() {
        if !sel.matchers.contains(EXCLUDE) {
            out.push("smoke");
        }
        if sel.names("ci_runner") || sel.names("ci_workflow") {
            out.push("filters the named metrics by a label only the pool metrics carry");
        }
        return out;
    }
    if sel.names("cicd_pipeline_name") {
        out.push("filters the pool metrics by a name they do not carry");
    }
    let of = |kind: &str| sel.has(&format!("ci_span_type=\"{kind}\""));
    if of("run") {
        if sel.names("ci_runner") {
            out.push("asks a run for a runner type, which only jobs have");
        }
        let one_workflow = sel
            .matcher_list()
            .iter()
            .any(|m| m.starts_with("ci_workflow=\""));
        if !one_workflow && !sel.has(POOL_EXCLUDE) {
            out.push("smoke");
        }
    } else if of("job") || of("queue") {
        if sel.names("ci_workflow") {
            out.push("asks a job for its workflow, which the pool metrics carry on runs only");
        }
        let took_a_runner = sel.has("ci_runner!=\"none\"")
            || sel.matcher_list().iter().any(|m| {
                ["linux_", "mac_", "windows_"]
                    .iter()
                    .any(|os| m.starts_with(&format!("ci_runner=~\"{os}")))
            });
        if !took_a_runner {
            out.push("counts jobs no runner took (skipped, or cancelled while waiting)");
        }
    } else {
        out.push("mixes runs, jobs and waits: a pool selector needs one ci_span_type");
    }
    out
}

/// Locate `ci-pipelines.json` across runfiles or workspace directories.
pub fn find_ci_pipelines_file() -> Result<PathBuf, String> {
    if let Ok(dir) = find_dashboards_dir() {
        let candidate = dir.join("ci-pipelines.json");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err("FileNotFoundError: ci-pipelines.json".to_string())
}

/// Top-level panels plus those nested inside collapsed rows (`p.get("panels", [])`).
pub fn all_panels(d: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    if let Some(panels) = d.get("panels").and_then(Value::as_array) {
        for p in panels {
            out.push(p);
            if let Some(nested) = p.get("panels").and_then(Value::as_array) {
                for sub in nested {
                    out.push(sub);
                }
            }
        }
    }
    out
}

/// Match `re.search(r"sum by \([^)]*cicd_pipeline_name", e)`.
fn has_sum_by_cicd_pipeline_name(e: &str) -> bool {
    let needle = "sum by (";
    let mut idx = 0;
    while let Some(rel) = e[idx..].find(needle) {
        let start = idx + rel + needle.len();
        let rest = &e[start..];
        let close_pos = rest.find(')').unwrap_or(rest.len());
        if rest[..close_pos].contains("cicd_pipeline_name") {
            return true;
        }
        idx = start;
    }
    false
}

fn title_repr(p: &Value) -> String {
    match p.get("title") {
        Some(v) => py_repr(v),
        None => "None".to_string(),
    }
}

/// Validate a parsed `ci-pipelines.json` value, returning `(exit_code, formatted_output)`.
pub fn check_ci_pipelines_dashboard(d: &Value) -> (i32, String) {
    let panels = all_panels(d);
    let mut failures: Vec<String> = Vec::new();

    for p in &panels {
        if let Some(targets) = p.get("targets").and_then(Value::as_array) {
            for t in targets {
                if let Some(expr) = t.get("expr").and_then(Value::as_str) {
                    let ref_id = t.get("refId").and_then(Value::as_str).unwrap_or("");
                    let selectors = cicd_selectors(expr);
                    let mut problems: Vec<&str> =
                        selectors.iter().flat_map(selector_problems).collect();
                    // An expression that reads none of the pool metrics has to carry the
                    // exclusion, whatever it reads.
                    if !selectors.iter().any(Selector::is_pool) && !expr.contains(EXCLUDE) {
                        problems.push("smoke");
                    }
                    problems.sort_unstable();
                    problems.dedup();
                    for problem in problems {
                        failures.push(if problem == "smoke" {
                            format!(
                                "smoke runs not excluded: panel {} ({})",
                                title_repr(p),
                                ref_id
                            )
                        } else {
                            format!("panel {} ({}) {}", title_repr(p), ref_id, problem)
                        });
                    }
                }
            }
        }
    }

    for p in &panels {
        let title_str = p.get("title").and_then(Value::as_str).unwrap_or("");
        if let Some(targets) = p.get("targets").and_then(Value::as_array) {
            for t in targets {
                let e = t.get("expr").and_then(Value::as_str).unwrap_or("");
                if e.contains("cicd_") && (e.contains("rate(") || e.contains("increase(")) {
                    failures.push(format!("panel {} uses rate()/increase()", title_repr(p)));
                }
                if e.contains("cicd_") && !e.contains("max_over_time(") {
                    failures.push(format!(
                        "panel {} drops restarted pods' counts",
                        title_repr(p)
                    ));
                }
                if e.contains("$workflow")
                    && (e.contains("ci_span_type=\"job\"")
                        || e.contains("ci_span_type=\"queue\"")
                        || e.contains("ci_span_type=\"step\""))
                {
                    failures.push(format!(
                        "panel {} filters job/step spans by workflow",
                        title_repr(p)
                    ));
                }
                if e.contains("histogram_quantile(")
                    && e.contains("ci_span_type=\"run\"")
                    && !has_sum_by_cicd_pipeline_name(e)
                {
                    failures.push(format!(
                        "panel {} pools every workflow into one p95",
                        title_repr(p)
                    ));
                }
                if title_str.starts_with("Failure rate")
                    && !e.contains("STATUS_CODE_OK|STATUS_CODE_ERROR")
                {
                    failures.push(
                        "failure rate denominator includes skipped/cancelled runs".to_string(),
                    );
                }
            }
        }
    }

    for p in &panels {
        let title_str = p.get("title").and_then(Value::as_str).unwrap_or("");
        if title_str.starts_with("Failure rate per stage") {
            let steps = p
                .get("fieldConfig")
                .and_then(|fc| fc.get("defaults"))
                .and_then(|def| def.get("thresholds"))
                .and_then(|th| th.get("steps"))
                .and_then(Value::as_array);
            let has_005 = steps
                .map(|arr| {
                    arr.iter().any(|s| {
                        s.get("value")
                            .and_then(Value::as_f64)
                            .map(|v| (v - 0.05).abs() < 1e-12)
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            if !has_005 {
                failures.push("experiment failure rate has no 5% stop-rule line".to_string());
            }
        }
    }

    if let Some(list) = d
        .get("templating")
        .and_then(|t| t.get("list"))
        .and_then(Value::as_array)
    {
        for v in list {
            let q = match v.get("query") {
                Some(Value::Object(obj)) => obj.get("query").and_then(Value::as_str).unwrap_or(""),
                Some(Value::String(s)) => s.as_str(),
                _ => "",
            };
            if v.get("name").and_then(Value::as_str) == Some("workflow") && !q.contains(EXCLUDE) {
                failures.push("smoke runs not excluded: variable 'workflow'".to_string());
            }
        }
    }

    let mut out = String::new();
    for f in &failures {
        out.push_str(&format!("FAIL  {}\n", f));
    }
    let verdict = if failures.is_empty() { "PASS" } else { "FAIL" };
    out.push_str(&format!(
        "{}  ci-pipelines checks ({} problems)\n",
        verdict,
        failures.len()
    ));
    let code = if failures.is_empty() { 0 } else { 1 };
    (code, out)
}

/// Validate a `ci-pipelines.json` file at `path`.
pub fn run_ci_pipelines_on_file(path: &Path) -> (i32, String) {
    match load_json_file(path) {
        Ok(d) => check_ci_pipelines_dashboard(&d),
        Err(e) => (1, format!("FAIL  {}\n", e)),
    }
}

/// Entry point matching `ci_pipelines_test.py`.
pub fn run_ci_pipelines_test() -> i32 {
    let path = match find_ci_pipelines_file() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let (code, out) = run_ci_pipelines_on_file(&path);
    print!("{}", out);
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_ci_pipelines_passes_on_real_dashboard() {
        let path = find_ci_pipelines_file().expect("ci-pipelines.json");
        let (code, out) = run_ci_pipelines_on_file(&path);
        assert_eq!(code, 0, "Output:\n{}", out);
        assert_eq!(out, "PASS  ci-pipelines checks (0 problems)\n");
    }

    #[test]
    fn test_ci_pipelines_catches_all_failure_modes() {
        let broken = json!({
            "panels": [
                {
                    "title": "Failure rate per stage",
                    "fieldConfig": {"defaults": {"thresholds": {"steps": [{"value": 0.1}]}}},
                    "targets": [
                        {
                            "refId": "A",
                            "expr": "rate(cicd_pipeline_run_count{ci_span_type=\"job\", workflow=\"$workflow\"}[5m])"
                        },
                        {
                            "refId": "B",
                            "expr": "histogram_quantile(0.95, sum by (le) (max_over_time(cicd_System{ci_span_type=\"run\", cicd_pipeline_name!~\"cicd-telemetry smoke.*\"}[5m])))"
                        }
                    ]
                }
            ],
            "templating": {
                "list": [
                    {"name": "workflow", "query": "label_values(cicd_pipeline_name)"}
                ]
            }
        });

        let (code, out) = check_ci_pipelines_dashboard(&broken);
        assert_eq!(code, 1);
        assert!(out.contains("FAIL  smoke runs not excluded: panel 'Failure rate per stage' (A)"));
        assert!(out.contains("FAIL  panel 'Failure rate per stage' uses rate()/increase()"));
        assert!(out.contains("FAIL  panel 'Failure rate per stage' drops restarted pods' counts"));
        assert!(
            out.contains("FAIL  panel 'Failure rate per stage' filters job/step spans by workflow")
        );
        assert!(
            out.contains("FAIL  panel 'Failure rate per stage' pools every workflow into one p95")
        );
        assert!(out.contains("FAIL  failure rate denominator includes skipped/cancelled runs"));
        assert!(out.contains("FAIL  experiment failure rate has no 5% stop-rule line"));
        assert!(out.contains("FAIL  smoke runs not excluded: variable 'workflow'"));
    }

    fn inc(selector: &str) -> String {
        format!("sum(max_over_time({selector}[1d]) - ({selector} offset 1d or max_over_time({selector}[1d]) * 0))")
    }

    fn problems_of(expr: &str) -> Vec<String> {
        let d = json!({"panels": [{"title": "P", "targets": [{"refId": "A", "expr": expr}]}]});
        let (_, out) = check_ci_pipelines_dashboard(&d);
        // Every line but the last, which is the verdict.
        let lines: Vec<&str> = out.lines().collect();
        lines[..lines.len() - 1]
            .iter()
            .filter_map(|l| l.strip_prefix("FAIL  "))
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn test_selectors_are_read_out_of_an_expression() {
        let e = r#"histogram_quantile(0.9, sum by (le, cicd_pipeline_name) (max_over_time(cicd_duration_seconds_bucket{ci_span_type="run", cicd_pipeline_name!~"a, b}c"}[1d]))) / cicd_pool_calls_total{ci_runner!="none"} + cicd_calls_total"#;
        let got = cicd_selectors(e);
        assert_eq!(
            got.iter().map(|s| s.metric.as_str()).collect::<Vec<_>>(),
            vec![
                "cicd_duration_seconds_bucket",
                "cicd_pool_calls_total",
                "cicd_calls_total"
            ]
        );
        // A comma or a brace inside a quoted value does not end the matcher.
        assert_eq!(
            got[0].matcher_list(),
            vec![
                r#"ci_span_type="run""#.to_string(),
                r#"cicd_pipeline_name!~"a, b}c""#.to_string()
            ]
        );
        assert!(got[1].is_pool() && got[1].has(r#"ci_runner!="none""#));
        // A metric written bare has no matchers at all, so nothing excludes anything.
        assert_eq!(got[2].matchers, "");
        assert!(got[0].names("cicd_pipeline_name") && !got[0].names("ci_runner"));
    }

    #[test]
    fn test_pool_selectors_as_the_dashboard_writes_them_pass() {
        for selector in [
            r#"cicd_pool_calls_total{ci_span_type="run", ci_workflow!~"cicd-telemetry smoke.*"}"#,
            r#"cicd_pool_calls_total{ci_span_type="run", ci_workflow="CI", ci_trigger="merge_queue"}"#,
            r#"cicd_pool_calls_total{ci_span_type="job", ci_trigger="merge_queue", ci_runner!="none"}"#,
            r#"cicd_pool_duration_seconds_bucket{ci_span_type="queue", ci_runner=~"linux_.*"}"#,
        ] {
            assert_eq!(
                problems_of(&inc(selector)),
                Vec::<String>::new(),
                "{selector}"
            );
        }
    }

    #[test]
    fn test_each_metric_set_is_filtered_by_its_own_labels() {
        let cases = [
            // The pool set has no job or workflow name to filter by.
            (
                r#"cicd_pool_calls_total{ci_span_type="job", ci_runner!="none", cicd_pipeline_name="bazel"}"#,
                "panel 'P' (A) filters the pool metrics by a name they do not carry",
            ),
            // The named set has no runner type and no ci_workflow.
            (
                r#"cicd_calls_total{ci_span_type="job", ci_runner="mac_hosted", cicd_pipeline_name!~"cicd-telemetry smoke.*"}"#,
                "panel 'P' (A) filters the named metrics by a label only the pool metrics carry",
            ),
            // A job no runner took has no wait and no run time.
            (
                r#"cicd_pool_duration_seconds_sum{ci_span_type="queue", ci_trigger="merge_queue"}"#,
                "panel 'P' (A) counts jobs no runner took (skipped, or cancelled while waiting)",
            ),
            (
                r#"cicd_pool_calls_total{ci_span_type="job", ci_runner=~".*"}"#,
                "panel 'P' (A) counts jobs no runner took (skipped, or cancelled while waiting)",
            ),
            (
                r#"cicd_pool_calls_total{ci_span_type="run", ci_runner!="none", ci_workflow="CI"}"#,
                "panel 'P' (A) asks a run for a runner type, which only jobs have",
            ),
            (
                r#"cicd_pool_calls_total{ci_span_type="job", ci_runner!="none", ci_workflow="CI"}"#,
                "panel 'P' (A) asks a job for its workflow, which the pool metrics carry on runs only",
            ),
            // Every run, the smoke gate's sample runs with it.
            (
                r#"cicd_pool_calls_total{ci_span_type="run"}"#,
                "smoke runs not excluded: panel 'P' (A)",
            ),
            (
                r#"cicd_pool_calls_total{ci_runner!="none"}"#,
                "panel 'P' (A) mixes runs, jobs and waits: a pool selector needs one ci_span_type",
            ),
        ];
        for (selector, want) in cases {
            assert_eq!(
                problems_of(&inc(selector)),
                vec![want.to_string()],
                "{selector}"
            );
        }
    }

    /// The exclusion has to be on every named selector, not merely somewhere in the
    /// expression: here the numerator leaves smoke runs out and the denominator counts them.
    #[test]
    fn test_smoke_exclusion_is_checked_per_selector() {
        let e = format!(
            "{} / {}",
            inc(
                r#"cicd_calls_total{ci_span_type="run", cicd_pipeline_name!~"cicd-telemetry smoke.*"}"#
            ),
            inc(r#"cicd_calls_total{ci_span_type="run"}"#)
        );
        assert_eq!(
            problems_of(&e),
            vec!["smoke runs not excluded: panel 'P' (A)".to_string()]
        );
    }
}
