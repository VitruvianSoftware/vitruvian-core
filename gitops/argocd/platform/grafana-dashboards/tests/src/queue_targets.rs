// Copyright (c) 2026 VitruvianSoftware
// SPDX-License-Identifier: MIT

//! Keeps the CI dashboard's "Queue targets" row true to what it says it shows.
//!
//! The row draws the merge queue's targets as lines and counts pull requests and queue
//! entries by the runs of two workflows. Three things outside the dashboard can make it
//! wrong without touching it, so each is read here:
//!
//! * the targets, in section 5 of `docs/engineering/ci-cd-approach.md`: a line has to sit at
//!   the "After phase 1" figure of its measure;
//! * `prune-pr-caches`, which runs once for each pull request that closes: the row counts
//!   closed pull requests by its runs;
//! * `CI`, which runs once for each merge group: the row counts queue entries by its runs.
//!
//! It also pins what each panel reads. A panel that drops `ci_trigger="merge_queue"` still
//! draws a line; it is only no longer the queue's.

use std::collections::BTreeSet;
use std::path::PathBuf;

use gitops_values_yaml as yaml;
use serde_json::Value;

use crate::ci_pipelines::{all_panels, cicd_selectors, EXCLUDE, POOL_EXCLUDE};

pub const APPROACH_DOC: &str = "docs/engineering/ci-cd-approach.md";
pub const CI_WORKFLOW: &str = ".github/workflows/ci.yaml";
pub const PRUNE_WORKFLOW: &str = ".github/workflows/prune-pr-caches.yaml";

/// A repository file the test target lists as data.
pub fn repo_file(rel: &str) -> Result<String, String> {
    let path: PathBuf = yaml::resolve_data_path("", rel);
    std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
}

/// One panel of the row.
pub struct Pin {
    /// The panel's title, whole.
    pub title: &'static str,
    /// The measure in the targets table whose "After phase 1" figure the panel's line
    /// marks, and whether the panel's unit is seconds (the table's is minutes). `None`
    /// for a panel that must have no line.
    pub target: Option<(&'static str, bool)>,
    /// Every selector the panel reads: the metric and its matchers.
    pub reads: &'static [(&'static str, &'static [&'static str])],
}

const QUEUE: &str = r#"ci_trigger="merge_queue""#;
const TOOK_A_RUNNER: &str = r#"ci_runner!="none""#;
/// A pull request that closed: `prune-pr-caches` on a branch. Its nightly sweep and a
/// hand-started run are on `main`.
const CLOSED: (&str, &[&str]) = (
    "cicd_pool_calls_total",
    &[
        r#"ci_span_type="run""#,
        r#"ci_workflow="prune-pr-caches""#,
        r#"ci_trigger="branch""#,
    ],
);

pub const PINS: &[Pin] = &[
    Pin {
        title: "Runner wait in the queue, Linux, p90 (previous 24h)",
        target: Some(("Runner wait, Linux, p90", true)),
        reads: &[(
            "cicd_pool_duration_seconds_bucket",
            &[r#"ci_span_type="queue""#, QUEUE, r#"ci_runner=~"linux_.*""#],
        )],
    },
    Pin {
        title: "Runner wait in the queue, Mac, p90 (previous 24h)",
        target: Some(("Runner wait, Mac, p90", true)),
        reads: &[(
            "cicd_pool_duration_seconds_bucket",
            &[r#"ci_span_type="queue""#, QUEUE, r#"ci_runner=~"mac_.*""#],
        )],
    },
    Pin {
        title: "Slowest merge-queue workflow, p90 run time (previous 24h)",
        target: Some(("Queue run time, p90", true)),
        // Runs that passed: the target is for the attempt that merged.
        reads: &[(
            "cicd_duration_seconds_bucket",
            &[
                r#"ci_span_type="run""#,
                QUEUE,
                r#"status_code="STATUS_CODE_OK""#,
                EXCLUDE,
            ],
        )],
    },
    Pin {
        title: "Workflow runs per closed pull request (previous 7 days)",
        target: Some(("Workflow runs per landed pull request", false)),
        // Every run, whatever started it and however it ended.
        reads: &[
            (
                "cicd_pool_calls_total",
                &[r#"ci_span_type="run""#, POOL_EXCLUDE],
            ),
            CLOSED,
        ],
    },
    Pin {
        title: "Jobs that took a runner, per queue entry (previous 7 days)",
        target: Some(("Jobs that take a runner, per queue entry", false)),
        reads: &[
            (
                "cicd_pool_calls_total",
                &[r#"ci_span_type="job""#, QUEUE, TOOK_A_RUNNER],
            ),
            // One entry: a first attempt of CI on a merge group. A re-run is the same entry.
            (
                "cicd_pool_calls_total",
                &[
                    r#"ci_span_type="run""#,
                    r#"ci_workflow="CI""#,
                    QUEUE,
                    r#"ci_retry="false""#,
                ],
            ),
        ],
    },
    Pin {
        title: "Runner minutes per closed pull request (previous 7 days)",
        // The target is per developer merge, which run and job events cannot count. A line
        // at that figure over minutes per closed pull request would compare two things.
        target: None,
        // A job span runs from the job's creation to its end, so the wait comes off.
        reads: &[
            (
                "cicd_pool_duration_seconds_sum",
                &[r#"ci_span_type="job""#, TOOK_A_RUNNER],
            ),
            (
                "cicd_pool_duration_seconds_sum",
                &[r#"ci_span_type="queue""#, TOOK_A_RUNNER],
            ),
            CLOSED,
        ],
    },
];

/// The cell under `column` in the row of `measure`, from whichever table of `doc` has both.
pub fn table_cell(doc: &str, measure: &str, column: &str) -> Result<String, String> {
    let cells = |line: &str| -> Vec<String> {
        line.trim()
            .trim_matches('|')
            .split('|')
            .map(|c| c.trim().to_string())
            .collect()
    };
    let mut header: Option<Vec<String>> = None;
    for line in doc.lines() {
        if !line.trim_start().starts_with('|') {
            header = None;
            continue;
        }
        let row = cells(line);
        match &header {
            None => header = Some(row),
            Some(h) if row.first().map(String::as_str) == Some(measure) => {
                if let Some(at) = h.iter().position(|c| c == column) {
                    return row
                        .get(at)
                        .cloned()
                        .ok_or_else(|| format!("row {measure:?} has no {column:?} cell"));
                }
            }
            Some(_) => {}
        }
    }
    Err(format!("no table row {measure:?} with a {column:?} column"))
}

/// The figure a target cell opens with: "5 min" is 5 minutes, "40" and "3 on Linux, plus
/// Mac jobs only when a Mac is needed" are counts. A cell stated any other way is refused,
/// so a target reworded into another unit cannot be read as the old one.
pub fn target_figure(cell: &str, in_seconds: bool) -> Result<f64, String> {
    let digits: String = cell
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let number: f64 = digits
        .parse()
        .map_err(|_| format!("target {cell:?} does not open with a number"))?;
    let rest = &cell[digits.len()..];
    let in_minutes = rest == " min" || rest.starts_with(" min ");
    match (in_seconds, in_minutes) {
        (true, true) => Ok(number * 60.0),
        (true, false) => Err(format!("target {cell:?} is not in minutes")),
        (false, true) => Err(format!(
            "target {cell:?} is a time, the panel shows a count"
        )),
        (false, false) if rest.is_empty() || rest.starts_with(' ') => Ok(number),
        (false, false) => Err(format!("target {cell:?} is not a plain count")),
    }
}

/// Where a panel draws its target line, if it draws one.
pub fn target_line(panel: &Value) -> Option<f64> {
    let defaults = panel.pointer("/fieldConfig/defaults")?;
    if defaults.pointer("/custom/thresholdsStyle/mode")?.as_str()? != "line" {
        return None;
    }
    defaults
        .pointer("/thresholds/steps")?
        .as_array()?
        .iter()
        .filter_map(|s| s.get("value").and_then(Value::as_f64))
        .next_back()
}

type Read = (String, BTreeSet<String>);

fn reads_of(panel: &Value) -> BTreeSet<Read> {
    panel
        .get("targets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|t| t.get("expr").and_then(Value::as_str))
        .flat_map(cicd_selectors)
        .map(|s| (s.metric.clone(), s.matcher_list().into_iter().collect()))
        .collect()
}

/// The ranges and offsets of an expression: `[1d]` and `offset 1d` both give "1d".
fn windows_of(expr: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = expr;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find(']') else {
            break;
        };
        out.insert(rest[open + 1..open + close].to_string());
        rest = &rest[open + close + 1..];
    }
    for part in expr.split("offset ").skip(1) {
        let word: String = part
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        out.insert(word);
    }
    out
}

/// Everything wrong with the row, one line each; empty when it is true to its sources.
pub fn check_queue_targets(dashboard: &Value, doc: &str, ci: &str, prune: &str) -> Vec<String> {
    let mut failures = Vec::new();
    let panels = all_panels(dashboard);

    for pin in PINS {
        let found: Vec<&&Value> = panels
            .iter()
            .filter(|p| p.get("title").and_then(Value::as_str) == Some(pin.title))
            .collect();
        let [panel] = found.as_slice() else {
            failures.push(format!(
                "{} panels titled {:?}, want 1",
                found.len(),
                pin.title
            ));
            continue;
        };

        let line = target_line(panel);
        match pin.target {
            None => {
                if let Some(at) = line {
                    failures.push(format!(
                        "{:?} draws a target line at {at}, and its target is for another measure",
                        pin.title
                    ));
                }
            }
            Some((measure, in_seconds)) => {
                let want = table_cell(doc, measure, "After phase 1")
                    .and_then(|cell| target_figure(&cell, in_seconds));
                match (want, line) {
                    (Err(e), _) => failures.push(format!("{:?}: {e}", pin.title)),
                    (Ok(want), None) => failures.push(format!(
                        "{:?} draws no target line; {APPROACH_DOC} says {want}",
                        pin.title
                    )),
                    (Ok(want), Some(at)) if (want - at).abs() > 1e-9 => failures.push(format!(
                        "{:?} draws its target at {at}; {APPROACH_DOC} says {want}",
                        pin.title
                    )),
                    (Ok(_), Some(_)) => {}
                }
            }
        }

        let want: BTreeSet<Read> = pin
            .reads
            .iter()
            .map(|(metric, matchers)| {
                (
                    metric.to_string(),
                    matchers.iter().map(|m| m.to_string()).collect(),
                )
            })
            .collect();
        let got = reads_of(panel);
        for read in got.difference(&want) {
            failures.push(format!(
                "{:?} reads {}{:?}, which is not what its title says",
                pin.title, read.0, read.1
            ));
        }
        for read in want.difference(&got) {
            failures.push(format!(
                "{:?} no longer reads {}{:?}",
                pin.title, read.0, read.1
            ));
        }

        let window = if pin.title.ends_with("(previous 24h)") {
            "1d"
        } else {
            "7d"
        };
        for expr in panel
            .get("targets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|t| t.get("expr").and_then(Value::as_str))
        {
            let windows = windows_of(expr);
            if windows.len() != 1 || !windows.contains(window) {
                failures.push(format!(
                    "{:?} looks back over {windows:?}; its title says {window}",
                    pin.title
                ));
            }
            if pin.title.contains("p90") && !expr.contains("histogram_quantile(0.9,") {
                failures.push(format!("{:?} does not read a p90", pin.title));
            }
        }
    }

    // The reason a workflow does not parse goes to the test log.
    let workflow = |name: &str, src: &str| -> Option<Value> {
        yaml::parse_doc(src)
            .map_err(|e| eprintln!("{name}: {e}"))
            .ok()
    };
    let (ci_doc, prune_doc) = (workflow(CI_WORKFLOW, ci), workflow(PRUNE_WORKFLOW, prune));
    match &prune_doc {
        None => failures.push(format!("{PRUNE_WORKFLOW} does not parse")),
        Some(w) => {
            if w.get("name").and_then(Value::as_str) != Some("prune-pr-caches") {
                failures.push(format!(
                    "{PRUNE_WORKFLOW} is no longer named prune-pr-caches: the row counts closed pull requests by that name"
                ));
            }
            if w.pointer("/on/pull_request/types") != Some(&serde_json::json!(["closed"])) {
                failures.push(format!(
                    "{PRUNE_WORKFLOW} no longer runs once for each closed pull request (on.pull_request.types is not [closed])"
                ));
            }
        }
    }
    match &ci_doc {
        None => failures.push(format!("{CI_WORKFLOW} does not parse")),
        Some(w) => {
            if w.get("name").and_then(Value::as_str) != Some("CI") {
                failures.push(format!(
                    "{CI_WORKFLOW} is no longer named CI: the row counts queue entries by that name"
                ));
            }
            if w.pointer("/on/merge_group").is_none() {
                failures.push(format!(
                    "{CI_WORKFLOW} no longer runs for a merge group (no on.merge_group)"
                ));
            }
        }
    }
    failures
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ci_pipelines::find_ci_pipelines_file;
    use crate::load_json_file;

    struct Real {
        dashboard: Value,
        doc: String,
        ci: String,
        prune: String,
    }

    fn real() -> Real {
        let path = find_ci_pipelines_file().expect("ci-pipelines.json");
        Real {
            dashboard: load_json_file(&path).expect("dashboard parses"),
            doc: repo_file(APPROACH_DOC).expect("the targets doc is test data"),
            ci: repo_file(CI_WORKFLOW).expect("ci.yaml is test data"),
            prune: repo_file(PRUNE_WORKFLOW).expect("prune-pr-caches.yaml is test data"),
        }
    }

    fn check(r: &Real) -> Vec<String> {
        check_queue_targets(&r.dashboard, &r.doc, &r.ci, &r.prune)
    }

    /// The one failure a change brings, or a panic naming what came instead.
    fn the_failure(r: &Real) -> String {
        let got = check(r);
        assert_eq!(got.len(), 1, "want one failure, got {got:#?}");
        got.into_iter().next().expect("one")
    }

    fn panel<'a>(d: &'a mut Value, title: &str) -> &'a mut Value {
        d.get_mut("panels")
            .and_then(Value::as_array_mut)
            .expect("panels")
            .iter_mut()
            .find(|p| p.get("title").and_then(Value::as_str) == Some(title))
            .unwrap_or_else(|| panic!("no panel {title:?}"))
    }

    fn rewrite_exprs(d: &mut Value, title: &str, from: &str, to: &str) {
        let targets = panel(d, title)
            .get_mut("targets")
            .and_then(Value::as_array_mut)
            .expect("targets");
        let mut changed = false;
        for t in targets {
            let expr = t.get("expr").and_then(Value::as_str).expect("expr");
            if expr.contains(from) {
                changed = true;
                t["expr"] = Value::String(expr.replace(from, to));
            }
        }
        assert!(changed, "{title:?} has no {from:?} to change");
    }

    #[test]
    fn test_row_is_true_to_the_targets_and_the_workflows() {
        assert_eq!(check(&real()), Vec::<String>::new());
    }

    #[test]
    fn test_every_panel_of_the_row_is_pinned() {
        let r = real();
        let panels = r
            .dashboard
            .get("panels")
            .and_then(Value::as_array)
            .expect("panels");
        let row = panels
            .iter()
            .position(|p| p.get("title").and_then(Value::as_str) == Some("Queue targets"))
            .expect("no Queue targets row");
        let in_row: Vec<&str> = panels[row + 1..]
            .iter()
            .take_while(|p| p.get("type").and_then(Value::as_str) != Some("row"))
            .filter(|p| p.get("targets").is_some())
            .filter_map(|p| p.get("title").and_then(Value::as_str))
            .collect();
        let pinned: Vec<&str> = PINS.iter().map(|p| p.title).collect();
        assert_eq!(in_row, pinned);
    }

    #[test]
    fn test_a_moved_target_is_caught() {
        let mut r = real();
        r.doc = r.doc.replace(
            "| Runner wait, Mac, p90 | 21.4 min in the queue (median 3.4) | 15 min |",
            "| Runner wait, Mac, p90 | 21.4 min in the queue (median 3.4) | 10 min |",
        );
        assert_eq!(
            the_failure(&r),
            format!("\"Runner wait in the queue, Mac, p90 (previous 24h)\" draws its target at 900; {APPROACH_DOC} says 600")
        );

        let mut r = real();
        panel(
            &mut r.dashboard,
            "Workflow runs per closed pull request (previous 7 days)",
        )["fieldConfig"]["defaults"]["thresholds"]["steps"][1]["value"] = serde_json::json!(76);
        assert!(the_failure(&r).contains("draws its target at 76"));

        let mut r = real();
        panel(
            &mut r.dashboard,
            "Jobs that took a runner, per queue entry (previous 7 days)",
        )["fieldConfig"]["defaults"]["custom"]["thresholdsStyle"]["mode"] =
            serde_json::json!("off");
        assert!(the_failure(&r).contains("draws no target line"));

        // A target restated in another unit is refused, not read as the old one.
        let mut r = real();
        r.doc = r
            .doc
            .replace("(median 11.6) | 5 min |", "(median 11.6) | 300 s |");
        assert!(the_failure(&r).contains("is not in minutes"));

        let mut r = real();
        r.doc = r
            .doc
            .replace("| Queue run time, p90 |", "| Queue time, p90 |");
        assert!(the_failure(&r).contains("no table row \"Queue run time, p90\""));
    }

    #[test]
    fn test_a_line_on_runner_minutes_is_caught() {
        let mut r = real();
        let defaults = &mut panel(
            &mut r.dashboard,
            "Runner minutes per closed pull request (previous 7 days)",
        )["fieldConfig"]["defaults"];
        defaults["custom"]["thresholdsStyle"] = serde_json::json!({"mode": "line"});
        defaults["thresholds"] = serde_json::json!({"steps": [{"value": null}, {"value": 325}]});
        assert!(the_failure(&r).contains("its target is for another measure"));
    }

    #[test]
    fn test_a_panel_reading_something_else_is_caught() {
        let linux = "Runner wait in the queue, Linux, p90 (previous 24h)";
        let cases: &[(&str, &str, &str)] = &[
            // Every trigger's waits, not the queue's.
            (linux, r#"ci_trigger="merge_queue", "#, ""),
            // Mac waits under the Linux title.
            (linux, r#"ci_runner=~"linux_.*""#, r#"ci_runner=~"mac_.*""#),
            // Failed and cancelled runs in the time of "the attempt that merged".
            (
                "Slowest merge-queue workflow, p90 run time (previous 24h)",
                r#"status_code="STATUS_CODE_OK", "#,
                "",
            ),
            // The nightly sweep counted as a closed pull request.
            (
                "Workflow runs per closed pull request (previous 7 days)",
                r#", ci_trigger="branch""#,
                "",
            ),
            // Re-runs counted as new queue entries.
            (
                "Jobs that took a runner, per queue entry (previous 7 days)",
                r#", ci_retry="false""#,
                "",
            ),
            // The wait counted as runner time.
            (
                "Runner minutes per closed pull request (previous 7 days)",
                r#"cicd_pool_duration_seconds_sum{ci_span_type="queue", ci_runner!="none"}"#,
                r#"cicd_pool_duration_seconds_sum{ci_span_type="job", ci_runner!="none"}"#,
            ),
        ];
        for (title, from, to) in cases {
            let mut r = real();
            rewrite_exprs(&mut r.dashboard, title, from, to);
            let got = check(&r);
            assert!(
                !got.is_empty() && got.iter().all(|f| f.contains(title) && f.contains("read")),
                "{title:?} without {from:?}: {got:#?}"
            );
        }
    }

    #[test]
    fn test_a_changed_percentile_or_window_is_caught() {
        let mut r = real();
        let mac = "Runner wait in the queue, Mac, p90 (previous 24h)";
        rewrite_exprs(
            &mut r.dashboard,
            mac,
            "histogram_quantile(0.9,",
            "histogram_quantile(0.95,",
        );
        assert_eq!(the_failure(&r), format!("{mac:?} does not read a p90"));

        let mut r = real();
        rewrite_exprs(&mut r.dashboard, mac, "[1d]", "[7d]");
        assert!(the_failure(&r).contains("its title says 1d"));

        let mut r = real();
        let runs = "Workflow runs per closed pull request (previous 7 days)";
        rewrite_exprs(&mut r.dashboard, runs, "offset 7d", "offset 1d");
        assert!(the_failure(&r).contains("its title says 7d"));
    }

    #[test]
    fn test_a_changed_workflow_is_caught() {
        let mut r = real();
        r.prune = r
            .prune
            .replace("    types: [closed]", "    types: [closed, reopened]");
        assert!(the_failure(&r).contains("no longer runs once for each closed pull request"));

        let mut r = real();
        r.prune = r
            .prune
            .replace("\nname: prune-pr-caches\n", "\nname: prune caches\n");
        assert!(the_failure(&r).contains("no longer named prune-pr-caches"));

        let mut r = real();
        r.ci = r.ci.replace("\nname: CI\n", "\nname: Checks\n");
        assert!(the_failure(&r).contains("no longer named CI"));

        let mut r = real();
        r.ci = r.ci.replace("\n  merge_group:", "\n  merge_groups:");
        assert!(the_failure(&r).contains("no longer runs for a merge group"));
    }

    #[test]
    fn test_target_figures() {
        assert_eq!(target_figure("5 min", true), Ok(300.0));
        assert_eq!(
            target_figure("5 min at five times today's load", true),
            Ok(300.0)
        );
        assert_eq!(target_figure("40", false), Ok(40.0));
        assert_eq!(
            target_figure("3 on Linux, plus Mac jobs only when a Mac is needed", false),
            Ok(3.0)
        );
        assert!(target_figure("5 minutes", true).is_err());
        assert!(target_figure("1%, held for 14 days", false).is_err());
        assert!(target_figure("5 min", false).is_err());
        assert!(target_figure("under 30%", false).is_err());
    }
}
