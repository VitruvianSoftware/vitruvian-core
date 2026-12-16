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

//! Overlap: how often do pull requests that would wait in the merge queue
//! together touch the same files, Bazel targets or CI units? Each main commit
//! is one squashed pull request; the presubmit planner and the dependency map
//! say what it reaches. See README.md.

use std::collections::{BTreeMap, HashMap};

use merge_queue_stats::flow::{author, Author};
use plan::{Engine, RdepsMap};

use crate::NoLiveQuery;

/// What a change reaches, as the presubmit planner sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reach {
    /// No Bazel target: documentation, or files no package owns.
    Nothing,
    /// The packages it changes, the tests that depend on them, and the CI
    /// units the planner wakes for it.
    Targets {
        packages: Vec<String>,
        tests: Vec<String>,
        units: Vec<String>,
    },
    /// Root or toolchain configuration: every target. Holds the planner's
    /// reason.
    Everything(String),
    /// The map does not know a changed package, so the planner would ask
    /// Bazel. Left out of every comparison rather than guessed.
    Unplaced(String),
}

pub fn reach(repo_root: &str, map: &RdepsMap, files: &[String]) -> Reach {
    let runner = NoLiveQuery;
    let mut e = Engine::new(repo_root, &runner);
    e.rdeps_map = Some(map.clone());
    let p = match e.compute_plan(files.to_vec(), "replay-base", "replay-head") {
        Ok(p) => p,
        Err(e) => return Reach::Unplaced(e),
    };
    if p.is_degraded {
        return Reach::Unplaced(p.sweep_reason);
    }
    if p.is_global_impact {
        return Reach::Everything(p.sweep_reason);
    }
    let packages = p.affected_packages.unwrap_or_default();
    if packages.is_empty() {
        return Reach::Nothing;
    }
    let mut units: Vec<String> = p.matrix.iter().map(|u| u.name.clone()).collect();
    units.sort();
    Reach::Targets {
        packages,
        tests: p.targets.unwrap_or_default(),
        units,
    }
}

/// One squashed pull request on main.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub id: String,
    pub subject: String,
    pub files: Vec<String>,
    pub reach: Reach,
}

/// The pull request number GitHub puts at the end of a squashed commit's
/// subject: "fix(x): y (#123)".
pub fn pr_number(subject: &str) -> Option<u64> {
    let s = subject.trim_end().strip_suffix(')')?;
    let (_, n) = s.rsplit_once("(#")?;
    n.parse().ok()
}

/// Lines of "pull request number, tab, branch name" to who opened each one.
pub fn parse_branches(text: &str) -> HashMap<u64, Author> {
    text.lines()
        .filter_map(|l| {
            let (n, branch) = l.split_once('\t')?;
            Some((n.trim().parse().ok()?, author(branch.trim())))
        })
        .collect()
}

/// "3,10,30" to the numbers of changes waiting together to look at. None
/// unless every one is a number of 2 or more.
pub fn parse_queued(v: &str) -> Option<Vec<usize>> {
    let l: Option<Vec<usize>> = v.split(',').map(|x| x.trim().parse().ok()).collect();
    l.filter(|l| l.iter().all(|n| *n >= 2))
}

// ------------------------------------------------------------ comparing

#[derive(Default)]
struct Names(HashMap<String, u32>);

impl Names {
    /// Sorted ids, so two lists can be compared by walking both once.
    fn ids<'a>(&mut self, names: impl Iterator<Item = &'a String>) -> Vec<u32> {
        let mut v: Vec<u32> = names
            .map(|n| {
                let next = self.0.len() as u32;
                *self.0.entry(n.clone()).or_insert(next)
            })
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

#[derive(Default)]
struct Sets {
    files: Vec<u32>,
    packages: Vec<u32>,
    /// Changed packages and the tests that depend on them.
    targets: Vec<u32>,
    units: Vec<u32>,
    everything: bool,
}

fn meet(a: &[u32], b: &[u32]) -> bool {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => return true,
        }
    }
    false
}

/// A change that reaches everything meets any change that reaches something.
fn reach_meets(a_all: bool, a: &[u32], b_all: bool, b: &[u32]) -> bool {
    match (a_all, b_all) {
        (true, true) => true,
        (true, false) => !b.is_empty(),
        (false, true) => !a.is_empty(),
        (false, false) => meet(a, b),
    }
}

/// What two changes have in common.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shared {
    pub file: bool,
    /// Both change the same package. Root and toolchain configuration is in
    /// no package, so two changes that reach everything share none.
    pub package: bool,
    /// Both change or reach the same target: a package either changes, a
    /// test that depends on a package of each, or anything at all when one
    /// reaches everything.
    pub target: bool,
    pub unit: bool,
}

/// What counts as a link between two changes that wait together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// A shared file or target, as the planner sees reach. This is what
    /// stops two changes being checked side by side: each can change what
    /// the other's checks see. The planner knows reach per package, and
    /// sends root and toolchain configuration everywhere, so it links more
    /// pairs than a finer dependency graph would.
    Reach,
    /// A shared file or changed package only: no dependency graph could
    /// give fewer links.
    Change,
}

impl Shared {
    pub fn linked(&self, by: By) -> bool {
        self.file
            || match by {
                By::Reach => self.target,
                By::Change => self.package,
            }
    }
}

/// What every pair of changes has in common. Unplaced changes are dropped
/// first: `len` is how many were kept.
pub struct Links {
    len: usize,
    cells: Vec<Shared>,
}

impl Links {
    pub fn new(changes: &[&Change]) -> Links {
        // Packages and tests share one set of names, so a package's id is
        // the same in `packages` and in `targets`.
        let (mut files, mut targets, mut units) =
            (Names::default(), Names::default(), Names::default());
        let sets: Vec<Sets> = changes
            .iter()
            .filter(|c| !matches!(c.reach, Reach::Unplaced(_)))
            .map(|c| {
                let mut s = Sets {
                    files: files.ids(c.files.iter()),
                    ..Sets::default()
                };
                match &c.reach {
                    Reach::Targets {
                        packages,
                        tests,
                        units: woken,
                    } => {
                        s.packages = targets.ids(packages.iter());
                        s.targets = targets.ids(packages.iter().chain(tests));
                        s.units = units.ids(woken.iter());
                    }
                    Reach::Everything(_) => s.everything = true,
                    Reach::Nothing | Reach::Unplaced(_) => {}
                }
                s
            })
            .collect();
        let len = sets.len();
        let mut cells = vec![Shared::default(); len * len];
        for i in 0..len {
            for j in i + 1..len {
                let (a, b) = (&sets[i], &sets[j]);
                let s = Shared {
                    file: meet(&a.files, &b.files),
                    package: meet(&a.packages, &b.packages),
                    target: reach_meets(a.everything, &a.targets, b.everything, &b.targets),
                    unit: reach_meets(a.everything, &a.units, b.everything, &b.units),
                };
                cells[i * len + j] = s;
                cells[j * len + i] = s;
            }
        }
        Links { len, cells }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, i: usize, j: usize) -> Shared {
        self.cells[i * self.len + j]
    }
}

/// How many pairs share what.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Pairs {
    pub compared: usize,
    pub file: usize,
    pub package: usize,
    pub target: usize,
    pub unit: usize,
    /// A file or a target.
    pub linked: usize,
}

/// Every pair that falls inside some run of `within` changes in a row; `None`
/// compares any two.
pub fn pairs(l: &Links, within: Option<usize>) -> Pairs {
    let mut p = Pairs::default();
    for i in 0..l.len() {
        let end = within.map_or(l.len(), |w| (i + w).min(l.len()));
        for j in i + 1..end {
            let s = l.get(i, j);
            p.compared += 1;
            p.file += s.file as usize;
            p.package += s.package as usize;
            p.target += s.target as usize;
            p.unit += s.unit as usize;
            p.linked += s.linked(By::Reach) as usize;
        }
    }
    p
}

/// Sizes of the groups the changes at `at` fall into, largest first. Two
/// changes are in one group when they are linked, directly or through other
/// changes of the group.
pub fn groups(l: &Links, at: &[usize], by: By) -> Vec<usize> {
    fn root(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    let mut parent: Vec<usize> = (0..at.len()).collect();
    for i in 0..at.len() {
        for j in i + 1..at.len() {
            if l.get(at[i], at[j]).linked(by) {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                parent[a] = b;
            }
        }
    }
    let mut size: BTreeMap<usize, usize> = BTreeMap::new();
    for i in 0..at.len() {
        *size.entry(root(&mut parent, i)).or_default() += 1;
    }
    let mut v: Vec<usize> = size.into_values().collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v
}

/// How `queued` changes waiting together split into groups, over many such
/// sets.
#[derive(Debug, PartialEq, Eq)]
pub struct Spread {
    pub sets: usize,
    pub groups_median: usize,
    pub largest_median: usize,
    /// Nine sets in ten have a largest group no bigger than this.
    pub largest_p90: usize,
}

/// The value at or below which `share` of the values fall (nearest rank).
fn rank(values: &mut [usize], share: f64) -> usize {
    values.sort_unstable();
    let n = values.len();
    values[((share * n as f64).ceil() as usize).clamp(1, n) - 1]
}

/// Every run of `queued` changes in a row, as they merged. None when there
/// are fewer changes than that.
pub fn spread(l: &Links, queued: usize, by: By) -> Option<Spread> {
    if queued == 0 || l.len() < queued {
        return None;
    }
    let (mut count, mut largest) = (Vec::new(), Vec::new());
    for first in 0..=l.len() - queued {
        let at: Vec<usize> = (first..first + queued).collect();
        let g = groups(l, &at, by);
        count.push(g.len());
        largest.push(g[0]);
    }
    Some(Spread {
        sets: count.len(),
        groups_median: rank(&mut count, 0.5),
        largest_median: rank(&mut largest, 0.5),
        largest_p90: rank(&mut largest, 0.9),
    })
}

/// The names most changes carry, most frequent first, then by name. Names
/// carried by one change only are left out.
pub fn most_shared(
    changes: &[&Change],
    names: impl Fn(&Change) -> Vec<String>,
    top: usize,
) -> Vec<(String, usize)> {
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for c in changes {
        let mut n = names(c);
        n.sort();
        n.dedup();
        for x in n {
            *count.entry(x).or_default() += 1;
        }
    }
    let mut v: Vec<(String, usize)> = count.into_iter().filter(|(_, n)| *n > 1).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(top);
    v
}

/// "core toolchain directory changed: tools/git/src/push.rs" names a file;
/// cut it to "tools/git" so reasons can be counted.
pub fn reason_kind(reason: &str) -> String {
    let Some((what, path)) = reason.split_once(": ") else {
        return reason.to_string();
    };
    let mut parts = path.split('/');
    let area = match (parts.next(), parts.next(), parts.next()) {
        (Some(a), Some(b), Some(_)) => format!("{a}/{b}"),
        _ => path.to_string(),
    };
    format!("{what}: {area}")
}

// ------------------------------------------------------------- report

fn count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn share(part: usize, whole: usize) -> String {
    if whole == 0 {
        return "-".to_string();
    }
    format!("{:.1}%", part as f64 * 100.0 / whole as f64)
}

/// What the report is built from.
pub struct Input<'a> {
    /// Oldest first.
    pub changes: &'a [Change],
    /// Who opened each pull request, when branch names were given.
    pub kinds: Option<&'a HashMap<u64, Author>>,
    /// How many changes waiting together to look at.
    pub queued: &'a [usize],
    pub from: &'a str,
    pub to: &'a str,
    pub map_commit: &'a str,
}

fn reach_table(changes: &[&Change]) -> String {
    let n = changes.len();
    let of = |f: fn(&Reach) -> bool| changes.iter().filter(|c| f(&c.reach)).count();
    let rows = [
        (
            "Some Bazel targets",
            of(|r| matches!(r, Reach::Targets { .. })),
        ),
        (
            "No Bazel target (documentation, files no package owns)",
            of(|r| matches!(r, Reach::Nothing)),
        ),
        (
            "Every target (root or toolchain configuration)",
            of(|r| matches!(r, Reach::Everything(_))),
        ),
        (
            "Not placed: the map does not know a changed package (left out below)",
            of(|r| matches!(r, Reach::Unplaced(_))),
        ),
    ];
    let mut s = "| Reaches | Pull requests | Share |\n|---|---:|---:|\n".to_string();
    for (what, k) in rows {
        s += &format!("| {what} | {} | {} |\n", count(k), share(k, n));
    }
    s
}

fn pairs_table(l: &Links, queued: &[usize]) -> String {
    let mut s = "| Two pull requests merged | Pairs | Same file | Same package | Same Bazel target | File or target | Same CI unit |\n|---|---:|---:|---:|---:|---:|---:|\n".to_string();
    let mut row = |what: String, p: Pairs| {
        s += &format!(
            "| {what} | {} | {} | {} | {} | {} | {} |\n",
            count(p.compared),
            share(p.file, p.compared),
            share(p.package, p.compared),
            share(p.target, p.compared),
            share(p.linked, p.compared),
            share(p.unit, p.compared),
        );
    };
    for w in queued {
        if *w >= 2 && *w <= l.len() {
            row(
                format!("in the same {w} merges in a row"),
                pairs(l, Some(*w)),
            );
        }
    }
    row("at any time in the period".to_string(), pairs(l, None));
    s += "\nSame package: both change it. Same Bazel target: both change a package, a test depends on a package of each, or one of them reaches every target.\n";
    s
}

fn spread_table(l: &Links, queued: &[usize], by: By) -> String {
    let mut s = "| Waiting together | Groups (median) | Largest group (median) | Largest group (9 times in 10, at most) |\n|---:|---:|---:|---:|\n".to_string();
    for w in queued {
        if let Some(sp) = spread(l, *w, by) {
            s += &format!(
                "| {w} | {} | {} | {} |\n",
                sp.groups_median, sp.largest_median, sp.largest_p90
            );
        }
    }
    s
}

fn top_table(head: &str, rows: &[(String, usize)], n: usize) -> String {
    if rows.is_empty() {
        return "None shared by two pull requests.\n".to_string();
    }
    let mut s = format!("| {head} | Pull requests | Share |\n|---|---:|---:|\n");
    for (name, k) in rows {
        s += &format!("| `{name}` | {} | {} |\n", count(*k), share(*k, n));
    }
    s
}

fn section(title: &str, changes: &[&Change], queued: &[usize]) -> String {
    let n = changes.len();
    let l = Links::new(changes);
    let noun = if n == 1 {
        "pull request"
    } else {
        "pull requests"
    };
    let mut s = format!("## {title}: {} {noun}\n\n", count(n));
    s += &reach_table(changes);
    if l.len() < 2 {
        return s;
    }
    s += "\n### How often two overlap\n\n";
    s += &pairs_table(&l, queued);
    s += "\n### How many could be checked side by side\n\n";
    s += "Pull requests waiting together fall into groups: two are in one group when they are linked, directly or through others. Groups can be checked side by side; inside a group each waits for the one before it. Every run of that many merges in a row is one sample.\n\n";
    s += "Linked by a shared file or Bazel target, as the planner sees reach today (per package, and everywhere for root or toolchain configuration, so more links than a finer dependency graph would give):\n\n";
    s += &spread_table(&l, queued, By::Reach);
    s += "\nLinked only by a shared file or changed package (no dependency graph could give fewer links):\n\n";
    s += &spread_table(&l, queued, By::Change);
    s += "\n### Files changed most often\n\n";
    s += &top_table("File", &most_shared(changes, |c| c.files.clone(), 10), n);
    s += "\n### Tests reached most often\n\n";
    s += &top_table(
        "Test",
        &most_shared(
            changes,
            |c| match &c.reach {
                Reach::Targets { tests, .. } => tests.clone(),
                _ => Vec::new(),
            },
            10,
        ),
        n,
    );
    s += "\n### CI units woken most often\n\n";
    s += &top_table(
        "Unit",
        &most_shared(
            changes,
            |c| match &c.reach {
                Reach::Targets { units, .. } => units.clone(),
                _ => Vec::new(),
            },
            10,
        ),
        n,
    );
    let reasons = most_shared(
        changes,
        |c| match &c.reach {
            Reach::Everything(why) => vec![reason_kind(why)],
            _ => Vec::new(),
        },
        10,
    );
    if !reasons.is_empty() {
        s += "\n### Why a pull request reaches every target\n\n";
        s += &top_table("Reason", &reasons, n);
    }
    s
}

pub fn report(i: &Input) -> String {
    let all: Vec<&Change> = i.changes.iter().collect();
    let mut s = format!(
        "# Pull request overlap: {} merges to main, {} to {}\n\n",
        count(all.len()),
        i.from,
        i.to
    );
    s += &format!(
        "Each merge is one squashed pull request. What it reaches is the presubmit planner's answer from the dependency map for {}.\n\n",
        i.map_commit
    );
    s += &section("All", &all, i.queued);
    let Some(kinds) = i.kinds else {
        return s;
    };
    let kind = |c: &Change| pr_number(&c.subject).and_then(|n| kinds.get(&n).copied());
    s += "\n## Who opened them\n\n| Opened by | Pull requests | Share |\n|---|---:|---:|\n";
    for a in Author::ALL {
        let k = all.iter().filter(|c| kind(c) == Some(a)).count();
        s += &format!(
            "| {} | {} | {} |\n",
            a.words(),
            count(k),
            share(k, all.len())
        );
    }
    let unknown = all.iter().filter(|c| kind(c).is_none()).count();
    if unknown > 0 {
        s += &format!(
            "| branch name not given | {} | {} |\n",
            count(unknown),
            share(unknown, all.len())
        );
    }
    let people: Vec<&Change> = all
        .iter()
        .copied()
        .filter(|c| kind(c) == Some(Author::People))
        .collect();
    s += "\n";
    s += &section("People and agents only", &people, i.queued);
    s
}

#[cfg(test)]
#[path = "overlap_tests.rs"]
mod tests;
