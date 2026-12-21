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

//! Replay recent main commits through the presubmit planner twice -- once with
//! the dependency map as it is (the rule from #4815) and once with its
//! `unit_packages` removed (the rule before it) -- and count how often each
//! Mac unit would wake under each. Neither rule contains the other: the new
//! one sleeps through changes the old one woke for, and wakes for packages a
//! unit's targets reach that the old one never followed. See README.md.

pub mod overlap;
pub mod per_file;

use std::collections::BTreeMap;

use plan::{is_mac_runner, Engine, QueryRunner, RdepsMap};

/// Refuses every live query. A commit whose plan needs one is skipped rather
/// than planned from a slow, differently-timed Bazel query.
pub struct NoLiveQuery;

impl QueryRunner for NoLiveQuery {
    fn query_test_rdeps(&self, _: &str, _: &[String]) -> Result<Vec<String>, String> {
        Err("live query not available in replay".to_string())
    }
}

/// What one commit does under both rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Both rules planned from the map.
    Planned {
        /// Sorted Mac unit names the old rule wakes.
        old: Vec<String>,
        /// Sorted Mac unit names the new rule wakes.
        new: Vec<String>,
        /// Each unit only the new rule wakes, with why: the changed packages
        /// its own targets reach, sorted.
        reached: BTreeMap<String, Vec<String>>,
    },
    /// The map did not cover the change (or it touched everything): not comparable.
    Skipped(String),
}

/// The map with the #4815 field removed: the planner then takes its older
/// rule for Mac units (a change, or an affected test, under the unit's own
/// packages).
pub fn without_unit_packages(m: &RdepsMap) -> RdepsMap {
    let mut o = m.clone();
    o.unit_packages = None;
    o
}

fn mac_units(p: &plan::Plan) -> Vec<String> {
    let mut v: Vec<String> = p
        .matrix
        .iter()
        .filter(|e| is_mac_runner(&e.runner))
        .map(|e| e.name.clone())
        .collect();
    v.sort();
    v
}

/// The packages a plan counts as changed, as the map names them ("apps/x").
fn changed_packages(p: &plan::Plan) -> Vec<String> {
    p.affected_packages
        .iter()
        .flatten()
        .map(|l| {
            let l = l.strip_prefix("//").unwrap_or(l);
            l.strip_suffix(":all").unwrap_or(l).to_string()
        })
        .collect()
}

/// Plans `files` under both rules.
pub fn replay_one(repo_root: &str, map: &RdepsMap, files: Vec<String>) -> Outcome {
    let runner = NoLiveQuery;
    let run = |m: &RdepsMap| -> Result<plan::Plan, String> {
        let mut e = Engine::new(repo_root, &runner);
        e.rdeps_map = Some(m.clone());
        e.compute_plan(files.clone(), "replay-base", "replay-head")
    };
    let new = match run(map) {
        Ok(p) => p,
        Err(e) => return Outcome::Skipped(e),
    };
    let old = match run(&without_unit_packages(map)) {
        Ok(p) => p,
        Err(e) => return Outcome::Skipped(e),
    };
    if new.is_degraded || old.is_degraded {
        return Outcome::Skipped("needs a live query".to_string());
    }
    if new.is_global_impact || old.is_global_impact {
        return Outcome::Skipped("touches everything".to_string());
    }
    let (old_units, new_units) = (mac_units(&old), mac_units(&new));
    let changed = changed_packages(&new);
    let mut reached = BTreeMap::new();
    for u in new_units.iter().filter(|u| !old_units.contains(u)) {
        let reach = map.unit_packages.as_ref().and_then(|up| up.get(u));
        let hit: Vec<String> = changed
            .iter()
            .filter(|c| reach.is_some_and(|r| r.contains(c)))
            .cloned()
            .collect();
        reached.insert(u.clone(), hit);
    }
    Outcome::Planned {
        old: old_units,
        new: new_units,
        reached,
    }
}

/// One wake only the new rule makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewOnly {
    pub commit: String,
    pub unit: String,
    /// The changed packages the unit's own targets reach. Empty means nothing
    /// explains the wake, which the planner's rule does not allow.
    pub reached: Vec<String>,
}

/// Per Mac unit: commits it wakes under the old and the new rule.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub planned: usize,
    pub skipped: usize,
    pub per_unit: BTreeMap<String, (usize, usize)>,
    /// How many wakes only the old rule makes: something under the unit's
    /// own packages changed, or a test the map lists there is affected, and
    /// the unit's targets reach none of the changed packages.
    pub old_only: usize,
    /// Wakes only the new rule makes. They are expected: the unit's own
    /// targets reach a changed package outside the unit's own packages. The
    /// old rule followed only the tests the map lists under those packages,
    /// and the map lists no manual test (every Swift test is manual), so it
    /// never saw that dependency. Only an entry with nothing reached is a
    /// bug to look at.
    pub new_only: Vec<NewOnly>,
}

pub fn tally(results: &[(String, Outcome)]) -> Tally {
    let mut t = Tally::default();
    for (id, r) in results {
        match r {
            Outcome::Skipped(_) => t.skipped += 1,
            Outcome::Planned { old, new, reached } => {
                t.planned += 1;
                for u in old {
                    t.per_unit.entry(u.clone()).or_default().0 += 1;
                    if !new.contains(u) {
                        t.old_only += 1;
                    }
                }
                for u in new {
                    t.per_unit.entry(u.clone()).or_default().1 += 1;
                    if !old.contains(u) {
                        t.new_only.push(NewOnly {
                            commit: id.clone(),
                            unit: u.clone(),
                            reached: reached.get(u).cloned().unwrap_or_default(),
                        });
                    }
                }
            }
        }
    }
    t
}

/// `git diff --name-only` output to a file list.
pub fn parse_files(out: &str) -> Vec<String> {
    out.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

pub fn render(t: &Tally) -> String {
    let mut s = format!(
        "{} commits compared, {} skipped (needed a live query or touched everything)\n\n",
        t.planned, t.skipped
    );
    s += &format!(
        "{:<34}{:>8}{:>8}{:>10}\n",
        "Mac unit", "old", "new", "change"
    );
    let (mut so, mut sn) = (0, 0);
    for (u, (o, n)) in &t.per_unit {
        so += o;
        sn += n;
        s += &format!("{:<34}{:>8}{:>8}{:>10}\n", u, o, n, delta(*o, *n));
    }
    s += &format!(
        "{:<34}{:>8}{:>8}{:>10}\n",
        "ALL Mac unit wakes",
        so,
        sn,
        delta(so, sn)
    );
    if t.old_only > 0 {
        s += &format!(
            "\nThe old rule woke a unit the new rule did not {} time(s): something under the unit's own\n\
             packages changed or was affected, and its targets reach none of the changed packages.\n",
            t.old_only
        );
    }
    let (explained, unexplained): (Vec<&NewOnly>, Vec<&NewOnly>) =
        t.new_only.iter().partition(|x| !x.reached.is_empty());
    if !explained.is_empty() {
        s += &format!(
            "\nThe new rule woke a unit the old rule did not {} time(s). Each time, a changed package is\n\
             one the unit's own targets reach from outside the unit's own packages. The old rule did\n\
             not follow those (README.md, \"What the Mac report says\"). Reach is per package, so a\n\
             unit that uses one file of a package wakes for any change in it.\n\n",
            explained.len()
        );
        // A commit that changed two reached packages counts under both.
        let mut by_edge: BTreeMap<(&str, &str), usize> = BTreeMap::new();
        for x in &explained {
            for p in &x.reached {
                *by_edge.entry((&x.unit, p)).or_default() += 1;
            }
        }
        let mut edges: Vec<((&str, &str), usize)> = by_edge.into_iter().collect();
        edges.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        s += &format!(
            "{:<34}{:>8}  {}\n",
            "Mac unit", "commits", "reached package"
        );
        for ((unit, pkg), n) in edges {
            s += &format!("{:<34}{:>8}  {}\n", unit, n, package_name(pkg));
        }
        s += "\n";
        for x in &explained {
            let pkgs: Vec<&str> = x.reached.iter().map(|p| package_name(p)).collect();
            s += &format!("  {}: {} reaches {}\n", x.commit, x.unit, pkgs.join(", "));
        }
    }
    if !unexplained.is_empty() {
        s += "\nWARNING: the new rule woke a unit although no changed package is one its targets reach.\n\
              The planner's rule does not allow that, so each of these is a bug to look at:\n";
        for x in &unexplained {
            s += &format!("  {}: {}\n", x.commit, x.unit);
        }
    }
    s
}

/// The map names the root package "".
fn package_name(p: &str) -> &str {
    if p.is_empty() {
        "(the root package)"
    } else {
        p
    }
}

fn delta(o: usize, n: usize) -> String {
    if o == 0 {
        return "-".to_string();
    }
    format!("{:+.0}%", (n as f64 - o as f64) * 100.0 / o as f64)
}

#[cfg(test)]
mod tests;
