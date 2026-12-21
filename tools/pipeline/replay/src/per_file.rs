// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! Per-file selection (`--per-file`): plan each commit with the dependency
//! map as it is, and with its per-file fields removed (`files`,
//! `unit_files`, and `unit_packages` cut back to macOS units, as maps were
//! before), and count every unit each wakes. The per-file rule should only
//! ever wake fewer units; a wake only it makes is listed, with the unit.

use std::collections::{BTreeMap, BTreeSet};

use plan::{Engine, Plan, RdepsMap};

use crate::NoLiveQuery;

/// The map as it was before per-file selection: no `files` or
/// `unit_files`, and `unit_packages` for the macOS units (`mac`) only.
pub fn without_per_file(m: &RdepsMap, mac: &BTreeSet<String>) -> RdepsMap {
    let mut o = m.clone();
    o.files = None;
    o.unit_files = None;
    o.unit_packages = m.unit_packages.as_ref().map(|up| {
        up.iter()
            .filter(|(k, _)| mac.contains(*k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    });
    o
}

/// One commit under both maps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Sorted unit names each wakes.
    Planned { old: Vec<String>, new: Vec<String> },
    /// The map did not cover the change, or it touched everything.
    Skipped(String),
}

fn units(p: &Plan) -> Vec<String> {
    let mut v: Vec<String> = p.matrix.iter().map(|e| e.name.clone()).collect();
    v.sort();
    v
}

/// Plans `files` with `new` (the map as it is) and `old` (without_per_file).
pub fn replay_one(repo_root: &str, new: &RdepsMap, old: &RdepsMap, files: Vec<String>) -> Outcome {
    let runner = NoLiveQuery;
    let run = |m: &RdepsMap| -> Result<Plan, String> {
        let mut e = Engine::new(repo_root, &runner);
        e.rdeps_map = Some(m.clone());
        e.compute_plan(files.clone(), "replay-base", "replay-head")
    };
    let (n, o) = match (run(new), run(old)) {
        (Ok(n), Ok(o)) => (n, o),
        (Err(e), _) | (_, Err(e)) => return Outcome::Skipped(e),
    };
    if n.is_degraded || o.is_degraded {
        return Outcome::Skipped("needs a live query".to_string());
    }
    if n.is_global_impact || o.is_global_impact {
        return Outcome::Skipped("touches everything".to_string());
    }
    Outcome::Planned {
        old: units(&o),
        new: units(&n),
    }
}

/// The counts over many commits.
#[derive(Debug, Default, PartialEq)]
pub struct Tally {
    pub planned: usize,
    pub skipped: usize,
    /// Unit wakes under each map, and of macOS units.
    pub old_wakes: usize,
    pub new_wakes: usize,
    pub old_mac: usize,
    pub new_mac: usize,
    /// Planned commits that wake no unit at all.
    pub old_none: usize,
    pub new_none: usize,
    /// Unit name to (old wakes, new wakes).
    pub by_unit: BTreeMap<String, (usize, usize)>,
    /// (commit, unit) for each wake only the per-file rule makes.
    pub only_new: Vec<(String, String)>,
}

pub fn tally(results: &[(String, Outcome)], mac: &BTreeSet<String>) -> Tally {
    let mut t = Tally::default();
    for (commit, o) in results {
        let Outcome::Planned { old, new } = o else {
            t.skipped += 1;
            continue;
        };
        t.planned += 1;
        t.old_wakes += old.len();
        t.new_wakes += new.len();
        t.old_mac += old.iter().filter(|u| mac.contains(*u)).count();
        t.new_mac += new.iter().filter(|u| mac.contains(*u)).count();
        t.old_none += usize::from(old.is_empty());
        t.new_none += usize::from(new.is_empty());
        for u in old {
            t.by_unit.entry(u.clone()).or_default().0 += 1;
        }
        for u in new {
            t.by_unit.entry(u.clone()).or_default().1 += 1;
            if !old.contains(u) {
                t.only_new.push((commit.clone(), u.clone()));
            }
        }
    }
    t
}

fn pct(old: usize, new: usize) -> String {
    if old == 0 {
        return "-".to_string();
    }
    format!("{:+.0}%", 100.0 * (new as f64 - old as f64) / old as f64)
}

pub fn render(t: &Tally) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "Per-file selection: {} commits planned ({} skipped: needed a live query or touched everything)\n\n",
        t.planned, t.skipped
    ));
    s.push_str("                   per package   per file   change\n");
    s.push_str(&format!(
        "unit wakes         {:>11}   {:>8}   {}\n",
        t.old_wakes,
        t.new_wakes,
        pct(t.old_wakes, t.new_wakes)
    ));
    s.push_str(&format!(
        "macOS unit wakes   {:>11}   {:>8}   {}\n",
        t.old_mac,
        t.new_mac,
        pct(t.old_mac, t.new_mac)
    ));
    s.push_str(&format!(
        "commits, no unit   {:>11}   {:>8}\n\n",
        t.old_none, t.new_none
    ));
    let mut rows: Vec<(&String, &(usize, usize))> = t.by_unit.iter().collect();
    rows.sort_by_key(|(n, (o, w))| (std::cmp::Reverse(o - w.min(o)), (*n).clone()));
    s.push_str("unit                                 per package   per file\n");
    for (n, (o, w)) in rows.iter().filter(|(_, (o, w))| o != w) {
        s.push_str(&format!("{n:<36} {o:>11}   {w:>8}\n"));
    }
    if t.only_new.is_empty() {
        s.push_str(
            "\nNo unit wakes under per-file selection that the per-package rule left asleep.\n",
        );
    } else {
        s.push_str("\nWakes only per-file selection makes (check each):\n");
        for (c, u) in &t.only_new {
            s.push_str(&format!("  {c} {u}\n"));
        }
    }
    s
}
