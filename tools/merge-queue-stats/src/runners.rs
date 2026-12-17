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

//! Runs and runners: what a landed pull request costs in workflow runs, how
//! long a job waits for a runner, and how much runner time the window used.
//!
//! Three readings, each on its own evidence:
//!
//! 1. **Workflow runs** are counted, not sampled: every run created in the
//!    window, by what started it and by workflow.
//! 2. **One queue entry** and **runner wait in the queue** come from every
//!    job of some of the window's merge groups, picked at random.
//! 3. **Runner time**, and runner wait across every kind of run, come from the
//!    jobs of a sample of runs. A handful of workflows hold nearly all the
//!    runner time, so the sample is drawn workflow by workflow, in proportion
//!    to each one's wall-clock time, and weighted back to every run.
//!
//! The picks are seeded from the repository and the window, so the same
//! question reads the same runs and prints the same figures. Each sampled
//! figure carries the range it is likely to sit in.
//!
//! A job's wait runs from GitHub creating it to a runner starting it. GitHub
//! creates a job once the jobs it needs have finished, so time spent blocked
//! on another job is not wait. A job cancelled before any runner took it has
//! no wait: it is counted beside the waits, never among them.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::flow::{num, secs, text};
use crate::json::Value;
use crate::pystr;
use crate::pytime;
use crate::stats::{minutes as min_words, percentile};

// ----------------------------------------------------------------- runs

/// One workflow run, as `GET /repos/{repo}/actions/runs` lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub id: u64,
    pub workflow: String,
    /// What started it: `pull_request`, `merge_group`, `push`, `workflow_run`...
    pub event: String,
    pub conclusion: String,
    pub branch: String,
    pub created: i64,
    /// When its last attempt started and when it last changed: its wall-clock.
    pub started: i64,
    pub updated: i64,
    /// How many times it was started: more than 1 when it was re-run.
    pub attempts: u64,
}

pub fn parse_run(v: &Value) -> Option<Run> {
    let created = secs(text(v, "created_at"))?;
    Some(Run {
        id: num(v, "id")?,
        workflow: text(v, "name").to_string(),
        event: text(v, "event").to_string(),
        conclusion: text(v, "conclusion").to_string(),
        branch: text(v, "head_branch").to_string(),
        created,
        started: secs(text(v, "run_started_at")).unwrap_or(created),
        updated: secs(text(v, "updated_at")).unwrap_or(created),
        attempts: num(v, "run_attempt").unwrap_or(1),
    })
}

/// The most wall-clock one run counts for when the sample is sized. A run
/// parked on an approval for a day did no more work for it.
pub const WALL_CAP_MIN: f64 = 120.0;

impl Run {
    /// Every job was skipped, so no runner was asked for: nothing to read.
    pub fn skipped(&self) -> bool {
        self.conclusion == "skipped"
    }

    fn wall(&self) -> f64 {
        ((self.updated - self.started) as f64 / 60.0).clamp(0.05, WALL_CAP_MIN)
    }
}

// ----------------------------------------------------------------- jobs

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Job {
    pub conclusion: String,
    pub labels: Vec<String>,
    /// The runner group that took the job; empty when none did.
    pub group: String,
    pub created: Option<i64>,
    pub started: Option<i64>,
    pub completed: Option<i64>,
}

/// The `jobs` of `GET /repos/{repo}/actions/runs/{id}/jobs`.
pub fn parse_jobs(jobs: &[Value]) -> Vec<Job> {
    jobs.iter()
        .map(|j| Job {
            conclusion: text(j, "conclusion").to_string(),
            labels: j
                .get("labels")
                .and_then(Value::as_arr)
                .unwrap_or(&[])
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            group: text(j, "runner_group_name").to_string(),
            created: secs(text(j, "created_at")),
            started: secs(text(j, "started_at")),
            completed: secs(text(j, "completed_at")),
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Os {
    Linux,
    Mac,
    Windows,
}

impl Os {
    pub fn words(&self) -> &'static str {
        match self {
            Os::Linux => "Linux",
            Os::Mac => "Mac",
            Os::Windows => "Windows",
        }
    }
}

/// The runners a job asks for: an operating system, on GitHub's hosted
/// runners or on the repository's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pool {
    pub os: Os,
    pub hosted: bool,
}

impl Pool {
    pub fn words(&self) -> String {
        let whose = if self.hosted { "hosted" } else { "self-hosted" };
        format!("{} {}", whose, self.os.words())
    }

    /// GitHub's list price for a minute on its standard hosted runner, in US
    /// dollars, read on 16 December 2026 from
    /// docs.github.com/en/billing/reference/actions-runner-pricing. A public
    /// repository is not charged it; it prices the same use on a private one.
    pub fn list_price(&self) -> Option<f64> {
        if !self.hosted {
            return None;
        }
        Some(match self.os {
            Os::Linux => 0.006,
            Os::Mac => 0.062,
            Os::Windows => 0.010,
        })
    }
}

/// What a `runs-on` label of one of GitHub's hosted images starts with.
/// `xcode-27` is this repository's name for a hosted Mac image.
const HOSTED: &[&str] = &["ubuntu", "macos", "xcode", "windows"];

/// The pool a job's `runs-on` labels name. Anything that is not one of
/// GitHub's hosted images is a runner of the repository's own.
pub fn pool(labels: &[String]) -> Pool {
    let labels: Vec<String> = labels.iter().map(|l| l.to_ascii_lowercase()).collect();
    let has = |word: &str| labels.iter().any(|l| l.contains(word));
    let os = if has("mac") || has("xcode") {
        Os::Mac
    } else if has("windows") {
        Os::Windows
    } else {
        Os::Linux
    };
    let hosted = !labels.iter().any(|l| l == "self-hosted")
        && labels
            .iter()
            .any(|l| HOSTED.iter().any(|h| l.starts_with(h)));
    Pool { os, hosted }
}

/// What became of a job that asked for a runner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Took {
    /// A runner took it: minutes waited for one, minutes it then ran.
    Ran { wait: f64, ran: f64 },
    /// It was cancelled before any runner took it, after this many minutes.
    Never { waited: f64 },
}

fn minutes(secs: i64) -> f64 {
    secs.max(0) as f64 / 60.0
}

/// None for a job that asked for no runner (skipped, or a check GitHub
/// records as a job), and for one still under way.
pub fn took(job: &Job) -> Option<Took> {
    if job.conclusion == "skipped" {
        return None;
    }
    let (created, done) = (job.created?, job.completed?);
    if job.group.is_empty() {
        // GitHub gives a job no runner took its creation time as its start,
        // so the time to its end is all waiting.
        return (job.conclusion == "cancelled").then(|| Took::Never {
            waited: minutes(done - created),
        });
    }
    let started = job.started?;
    Some(Took::Ran {
        wait: minutes(started - created),
        ran: minutes(done - started),
    })
}

/// A wait this long, in minutes, is called long.
pub const LONG_WAIT_MIN: f64 = 5.0;

/// What the jobs of some runs came to, pool by pool.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tally {
    /// Minutes each job a runner took waited for one.
    pub waits: BTreeMap<Pool, Vec<f64>>,
    /// Minutes those jobs then ran, added up.
    pub ran: BTreeMap<Pool, f64>,
    /// Minutes each job cancelled before a runner took it had waited. GitHub
    /// cancels the jobs a run had not reached yet the moment it creates
    /// them, so most of these waited no time at all.
    pub never: BTreeMap<Pool, Vec<f64>>,
}

impl Tally {
    pub fn add(&mut self, job: &Job) {
        let pool = pool(&job.labels);
        match took(job) {
            Some(Took::Ran { wait, ran }) => {
                self.waits.entry(pool).or_default().push(wait);
                *self.ran.entry(pool).or_insert(0.0) += ran;
            }
            Some(Took::Never { waited }) => self.never.entry(pool).or_default().push(waited),
            None => {}
        }
    }

    pub fn of<'a>(jobs: impl IntoIterator<Item = &'a Job>) -> Tally {
        let mut out = Tally::default();
        jobs.into_iter().for_each(|j| out.add(j));
        out
    }

    /// Jobs a runner took.
    pub fn taken(&self) -> usize {
        self.waits.values().map(Vec::len).sum()
    }

    /// Minutes on runners.
    pub fn minutes(&self) -> f64 {
        self.ran.values().sum()
    }

    /// The jobs cancelled before a runner took them that had waited long.
    pub fn gave_up(&self) -> impl Iterator<Item = (&Pool, &f64)> {
        self.never
            .iter()
            .flat_map(|(p, waits)| waits.iter().map(move |w| (p, w)))
            .filter(|(_, w)| **w > LONG_WAIT_MIN)
    }
}

// --------------------------------------------------------------- chance

/// SplitMix64: a few lines, and the same numbers on every machine, which is
/// all a sample that must be repeatable asks for.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `n`, each equally likely. `n` must not be 0.
    pub fn below(&mut self, n: usize) -> usize {
        let n = n as u64;
        // Numbers past the last whole multiple of n would favour the low
        // remainders: draw again.
        let limit = u64::MAX - u64::MAX % n;
        loop {
            let x = self.next();
            if x < limit {
                return (x % n) as usize;
            }
        }
    }

    /// `k` different numbers below `n` (all of them when k >= n), each set
    /// equally likely, in the order drawn.
    pub fn pick(&mut self, n: usize, k: usize) -> Vec<usize> {
        let mut all: Vec<usize> = (0..n).collect();
        let k = k.min(n);
        for i in 0..k {
            let j = i + self.below(n - i);
            all.swap(i, j);
        }
        all.truncate(k);
        all
    }
}

/// FNV-1a, 64 bits.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

/// The seed for one question: the repository, however its name is
/// capitalised, and the window.
pub fn seed(repo: &str, since: i64, until: i64) -> u64 {
    fnv1a(format!("{} {} {}", repo.to_ascii_lowercase(), since, until).as_bytes())
}

// ----------------------------------------------------------------- plan

/// Runs that are sampled together: one workflow started one way, or the
/// small ones started the same way.
#[derive(Clone, Debug, PartialEq)]
pub struct Stratum {
    pub name: String,
    /// Indexes into the runs: every run of the stratum, and the ones to read.
    pub all: Vec<usize>,
    pub picked: Vec<usize>,
}

/// The share of the window's wall-clock whose workflows get a stratum each.
/// The rest are pooled by what started them.
pub const OWN_STRATA: f64 = 0.95;

/// The fewest runs read from a stratum, or all it has if it has fewer: a
/// spread cannot be told from one.
pub const MIN_PICK: usize = 3;

/// The runs that did not end as skipped, in strata, with about `want` of them
/// picked: each stratum in proportion to its share of wall-clock time.
pub fn strata(runs: &[Run], want: usize, rng: &mut Rng) -> Vec<Stratum> {
    let mut pairs: BTreeMap<(&str, &str), (f64, Vec<usize>)> = BTreeMap::new();
    for (i, r) in runs.iter().enumerate().filter(|(_, r)| !r.skipped()) {
        let slot = pairs
            .entry((&r.workflow, &r.event))
            .or_insert((0.0, Vec::new()));
        slot.0 += r.wall();
        slot.1.push(i);
    }
    let whole: f64 = pairs.values().map(|p| p.0).sum();
    let mut order: Vec<(&(&str, &str), &(f64, Vec<usize>))> = pairs.iter().collect();
    order.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0).then(a.0.cmp(b.0)));
    let mut named: BTreeMap<String, (f64, Vec<usize>)> = BTreeMap::new();
    let mut before = 0.0;
    for ((workflow, event), (wall, members)) in order {
        let name = if before < OWN_STRATA * whole {
            format!("{} ({})", workflow, event)
        } else {
            format!("other ({})", event)
        };
        before += wall;
        let slot = named.entry(name).or_insert((0.0, Vec::new()));
        slot.0 += wall;
        slot.1.extend(members);
    }
    named
        .into_iter()
        .map(|(name, (wall, mut all))| {
            all.sort_by_key(|&i| runs[i].id);
            let fair = pystr::round_half_even(want as f64 * wall / whole) as usize;
            let picked = rng
                .pick(all.len(), fair.max(MIN_PICK))
                .into_iter()
                .map(|at| all[at])
                .collect();
            Stratum { name, all, picked }
        })
        .collect()
}

/// The merge groups built in the window, in branch order: the queue branch
/// of each and its runs (indexes into the runs).
pub fn groups(runs: &[Run]) -> Vec<(String, Vec<usize>)> {
    let mut out: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, r) in runs.iter().enumerate() {
        if r.event == "merge_group" {
            out.entry(&r.branch).or_default().push(i);
        }
    }
    out.into_iter().map(|(b, v)| (b.to_string(), v)).collect()
}

/// Which runs to read the jobs of.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub strata: Vec<Stratum>,
    /// The merge groups picked, and how many the window built.
    pub groups: Vec<(String, Vec<usize>)>,
    pub built: usize,
}

pub fn plan(runs: &[Run], want_runs: usize, want_groups: usize, seed: u64) -> Plan {
    let mut rng = Rng::new(seed);
    let all = groups(runs);
    let mut at = rng.pick(all.len(), want_groups);
    at.sort_unstable();
    Plan {
        built: all.len(),
        groups: at.into_iter().map(|i| all[i].clone()).collect(),
        strata: strata(runs, want_runs, &mut rng),
    }
}

impl Plan {
    /// The runs whose jobs the report needs, each once, lowest id first.
    pub fn to_read(&self, runs: &[Run]) -> Vec<u64> {
        let picked = self.strata.iter().flat_map(|s| s.picked.iter());
        let grouped = self.groups.iter().flat_map(|g| g.1.iter());
        let mut ids: Vec<u64> = picked
            .chain(grouped)
            .filter(|&&i| !runs[i].skipped())
            .map(|&i| runs[i].id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }
}

// ------------------------------------------------------------- estimates

/// A total for every run, told from the sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    pub total: f64,
    /// Half the width of the range the real total is in 19 times in 20.
    pub half: f64,
}

/// The window's total of `value` (a figure for one run): each stratum's mean
/// over its picked runs, times its size.
pub fn estimate(strata: &[Stratum], value: &dyn Fn(usize) -> f64) -> Estimate {
    let (mut total, mut variance) = (0.0, 0.0);
    for s in strata.iter().filter(|s| !s.picked.is_empty()) {
        let (n, size) = (s.picked.len() as f64, s.all.len() as f64);
        let values: Vec<f64> = s.picked.iter().map(|&i| value(i)).collect();
        let mean = values.iter().sum::<f64>() / n;
        total += size * mean;
        if n > 1.0 {
            let spread = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0);
            // The last factor: a stratum read whole leaves nothing to chance.
            variance += size * size * spread / n * (1.0 - n / size);
        }
    }
    Estimate {
        total,
        half: 1.96 * variance.sqrt(),
    }
}

/// Nearest rank over weighted values: the smallest value with at least
/// `fraction` of the weight at or below it. None for no values.
pub fn weighted_percentile(pairs: &[(f64, f64)], fraction: f64) -> Option<f64> {
    let mut ordered = pairs.to_vec();
    ordered.sort_by(|a, b| a.0.total_cmp(&b.0));
    let goal = fraction * ordered.iter().map(|p| p.1).sum::<f64>() - 1e-9;
    let mut below = 0.0;
    for (value, weight) in &ordered {
        below += weight;
        if below >= goal {
            return Some(*value);
        }
    }
    ordered.last().map(|p| p.0)
}

/// Something sampled whole (a merge group, a run): what its jobs waited, and
/// how many jobs of the window each of them stands for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unit {
    pub weight: f64,
    pub waits: Vec<f64>,
}

/// How many times a sample is drawn again from itself to size a range.
pub const RESAMPLES: usize = 1000;

/// Where the real p90 is likely to sit, given that only a sample was read:
/// the 5th and 95th percentile of the p90 over `RESAMPLES` redraws. Whole
/// units are redrawn, stratum by stratum, because the jobs of one merge
/// group or run wait together. None when fewer than two units hold a wait.
pub fn p90_range(strata: &[Vec<Unit>], rng: &mut Rng) -> Option<(f64, f64)> {
    let holding = strata
        .iter()
        .flatten()
        .filter(|u| !u.waits.is_empty())
        .count();
    if holding < 2 {
        return None;
    }
    let mut seen = Vec::new();
    for _ in 0..RESAMPLES {
        let mut drawn: Vec<(f64, f64)> = Vec::new();
        for units in strata.iter().filter(|u| !u.is_empty()) {
            for _ in 0..units.len() {
                let unit = &units[rng.below(units.len())];
                drawn.extend(unit.waits.iter().map(|w| (*w, unit.weight)));
            }
        }
        seen.extend(weighted_percentile(&drawn, 0.9));
    }
    Some((percentile(&seen, 0.05)?, percentile(&seen, 0.95)?))
}

// ----------------------------------------------------------------- budget

/// The most requests one run makes unless `--requests` says otherwise.
/// GitHub allows a token 5,000 an hour (15,000 in some organizations) and
/// counts everything that token does: a run that takes them all leaves the
/// token's other users refused until the hour is up.
pub const MAX_REQUESTS: usize = 4000;

const ALLOWANCE: &str = "GitHub allows a token 5,000 to 15,000 requests an hour and counts \
                         everything that token does.";

/// Why reading the jobs of `needed` more runs must not start, after `made`
/// requests: None when it fits in `budget`.
pub fn over_budget(made: usize, needed: usize, budget: usize) -> Option<String> {
    if made + needed <= budget {
        return None;
    }
    Some(format!(
        "reading the jobs of {} runs would bring this run to about {} requests to GitHub, \
         and it may make {}. {} Read fewer with --groups and --sample, or allow more with \
         --requests.",
        count(needed),
        count(made + needed),
        count(budget),
        ALLOWANCE
    ))
}

/// Why listing the window's runs stopped after `made` requests.
pub fn listing_over_budget(made: usize, budget: usize) -> String {
    format!(
        "listing the window's workflow runs has taken {} requests to GitHub, and this run \
         may make {}. {} Ask for a shorter window, or allow more with --requests.",
        count(made),
        count(budget),
        ALLOWANCE
    )
}

// --------------------------------------------------------------- report

/// Everything the report prints, gathered.
pub struct Input<'a> {
    pub repo: &'a str,
    pub since: i64,
    pub until: i64,
    /// Every workflow run created in the window, each once, lowest id first.
    pub runs: &'a [Run],
    /// Pull requests merged in the window, and how many of them a person or
    /// an agent opened.
    pub merged: usize,
    pub by_people: usize,
    pub plan: &'a Plan,
    /// The jobs of the runs the plan asked for, by run id.
    pub jobs: &'a HashMap<u64, Vec<Job>>,
    /// What the plan was drawn with; the ranges are drawn from it too.
    pub seed: u64,
}

const DASH: &str = "\u{2013}";

/// A whole number with commas between its thousands: 66,959.
fn whole(x: f64) -> String {
    let digits = format!("{}", x.round().max(0.0) as u64);
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn count(n: usize) -> String {
    whole(n as f64)
}

fn share(part: f64, of: f64) -> String {
    if of <= 0.0 {
        return DASH.into();
    }
    format!("{}%", pystr::format_fixed(100.0 * part / of, 1))
}

/// `n` of `all`, with its share: "560 of 1,101 (50.9%)".
fn out_of(n: usize, all: usize) -> String {
    format!(
        "{} of {} ({})",
        count(n),
        count(all),
        share(n as f64, all as f64)
    )
}

/// `total` for each of `by`, to one decimal.
fn each(total: f64, by: usize) -> String {
    if by == 0 {
        return DASH.into();
    }
    pystr::format_fixed(total / by as f64, 1)
}

fn dollars(x: f64, by: usize) -> String {
    if by == 0 {
        return DASH.into();
    }
    format!("${}", pystr::format_fixed(x / by as f64, 2))
}

/// The half-width of an estimate as a share of it: "±16%".
fn give_or_take(e: &Estimate) -> String {
    if e.total <= 0.0 {
        return DASH.into();
    }
    format!(
        "\u{b1}{}%",
        pystr::format_fixed(100.0 * e.half / e.total, 0)
    )
}

fn between(range: Option<(f64, f64)>) -> String {
    match range {
        None => DASH.into(),
        Some((low, high)) => format!(
            "{} and {} min",
            pystr::format_fixed(low, 1),
            pystr::format_fixed(high, 1)
        ),
    }
}

/// A range from redrawing `read` merge groups, narrowed for the share of the
/// window's `built` groups they are: a redraw treats the groups read as a
/// few of endlessly many, and the more of them were read, the less is left
/// to chance. With every group read the p90 is the window's own.
fn narrowed(range: Option<(f64, f64)>, p90: Option<f64>, read: usize, built: usize) -> String {
    if read >= built {
        return "every group read".into();
    }
    let left = (1.0 - read as f64 / built as f64).sqrt();
    match (range, p90) {
        (Some((low, high)), Some(at)) => {
            between(Some((at + (low - at) * left, at + (high - at) * left)))
        }
        _ => DASH.into(),
    }
}

fn over(waits: &[f64], limit: f64) -> String {
    let n = waits.iter().filter(|w| **w > limit).count();
    share(n as f64, waits.len() as f64)
}

/// A row of a wait table: every pool of an operating system, or one pool.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Of {
    Os(Os),
    Pool(Pool),
}

impl Of {
    fn has(&self, p: &Pool) -> bool {
        match self {
            Of::Os(os) => p.os == *os,
            Of::Pool(pool) => p == pool,
        }
    }

    fn words(&self) -> String {
        match self {
            Of::Os(os) => os.words().into(),
            Of::Pool(p) => format!(
                "{}, {}",
                p.os.words(),
                if p.hosted { "hosted" } else { "self-hosted" }
            ),
        }
    }

    fn waits(&self, t: &Tally) -> Vec<f64> {
        let held = t.waits.iter().filter(|(p, _)| self.has(p));
        held.flat_map(|(_, w)| w.iter().copied()).collect()
    }
}

/// The rows for some pools: each operating system, and under one that has
/// both hosted runners and the repository's own, each of the two.
fn rows(pools: &BTreeSet<Pool>) -> Vec<Of> {
    let mut out = Vec::new();
    for os in [Os::Linux, Os::Mac, Os::Windows] {
        let of: Vec<&Pool> = pools.iter().filter(|p| p.os == os).collect();
        if of.is_empty() {
            continue;
        }
        out.push(Of::Os(os));
        if of.len() > 1 {
            out.extend(of.into_iter().map(|p| Of::Pool(*p)));
        }
    }
    out
}

fn tick(event: &str) -> String {
    format!("`{}`", event)
}

/// Runs counted by a name, busiest first: (name, runs, of them skipped).
fn busiest<'a>(runs: &'a [Run], name: impl Fn(&'a Run) -> &'a str) -> Vec<(&'a str, usize, usize)> {
    let mut by: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for r in runs {
        let slot = by.entry(name(r)).or_insert((0, 0));
        slot.0 += 1;
        slot.1 += r.skipped() as usize;
    }
    let mut out: Vec<(&str, usize, usize)> = by.into_iter().map(|(k, v)| (k, v.0, v.1)).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    out
}

/// How many workflows the report names.
pub const TOP_WORKFLOWS: usize = 10;

fn runs_part(i: &Input, lines: &mut Vec<String>) {
    let total = i.runs.len();
    let skipped = i.runs.iter().filter(|r| r.skipped()).count();
    let rerun = i.runs.iter().filter(|r| r.attempts > 1).count();
    lines.push(format!(
        "**Workflow runs:** {} created in the window, every one counted",
        count(total)
    ));
    lines.push(String::new());
    lines.push("| | |".into());
    lines.push("|---|---|".into());
    lines.push(format!(
        "| Per merged pull request | {} ({} merged) |",
        each(total as f64, i.merged),
        count(i.merged)
    ));
    lines.push(format!(
        "| Per merge by people and agents | {} ({} merged) |",
        each(total as f64, i.by_people),
        count(i.by_people)
    ));
    lines.push(format!(
        "| Ended as skipped, so no job ran | {} ({}) |",
        count(skipped),
        share(skipped as f64, total as f64)
    ));
    lines.push(format!(
        "| Re-run at least once | {} ({}) |",
        count(rerun),
        share(rerun as f64, total as f64)
    ));
    lines.push(String::new());
    let row = |name: String, n: usize, skipped: usize| {
        format!(
            "| {} | {} | {} | {} ({}) |",
            name,
            count(n),
            each(n as f64, i.merged),
            count(skipped),
            share(skipped as f64, n as f64)
        )
    };
    lines.push("| Started by | Runs | Per merged PR | Skipped |".into());
    lines.push("|---|---|---|---|".into());
    for (event, n, s) in busiest(i.runs, |r| &r.event) {
        lines.push(row(tick(event), n, s));
    }
    lines.push(String::new());
    lines.push("| Workflows that start most often | Runs | Per merged PR | Skipped |".into());
    lines.push("|---|---|---|---|".into());
    for (workflow, n, s) in busiest(i.runs, |r| &r.workflow)
        .into_iter()
        .take(TOP_WORKFLOWS)
    {
        lines.push(row(workflow.replace('|', "/"), n, s));
    }
    lines.push(String::new());
}

/// Median and p90 of a count, as whole numbers.
fn counts(values: &[usize]) -> String {
    let v: Vec<f64> = values.iter().map(|n| *n as f64).collect();
    let at = |f: f64| percentile(&v, f).map_or(DASH.into(), whole);
    format!("median {}, p90 {}", at(0.5), at(0.9))
}

fn queue_part(i: &Input, lines: &mut Vec<String>) {
    let groups = &i.plan.groups;
    if groups.is_empty() {
        lines.push("**One queue entry:** no merge group was built in this window".into());
        lines.push(String::new());
        return;
    }
    let read = groups.len();
    let tallies: Vec<Tally> = groups
        .iter()
        .map(|(_, runs)| {
            let jobs = runs.iter().filter_map(|&at| i.jobs.get(&i.runs[at].id));
            Tally::of(jobs.flatten())
        })
        .collect();
    let pools: BTreeSet<Pool> = tallies
        .iter()
        .flat_map(|t| t.waits.keys().chain(t.never.keys()))
        .copied()
        .collect();
    let taken: Vec<usize> = tallies.iter().map(Tally::taken).collect();
    let of_all = |n: usize| out_of(n, read);

    lines.push(if read >= i.plan.built {
        format!(
            "**One queue entry:** every job of all {} merge groups built",
            count(read)
        )
    } else {
        format!(
            "**One queue entry:** every job of {} of the {} merge groups built, picked at random",
            count(read),
            count(i.plan.built)
        )
    });
    lines.push(String::new());
    lines.push("| | |".into());
    lines.push("|---|---|".into());
    lines.push(format!(
        "| Workflow runs | {} |",
        counts(&groups.iter().map(|g| g.1.len()).collect::<Vec<_>>())
    ));
    lines.push(format!(
        "| Jobs a runner took | {}, mean {} |",
        counts(&taken),
        each(taken.iter().sum::<usize>() as f64, read)
    ));
    for p in &pools {
        let n: usize = tallies
            .iter()
            .map(|t| t.waits.get(p).map_or(0, Vec::len))
            .sum();
        lines.push(format!(
            "| of them on {} runners | mean {} |",
            p.words(),
            each(n as f64, read)
        ));
    }
    let mac = |p: &Pool| p.os == Os::Mac;
    lines.push(format!(
        "| Asked for a Mac runner | {} |",
        of_all(
            tallies
                .iter()
                .filter(|t| t.waits.keys().chain(t.never.keys()).any(mac))
                .count()
        )
    ));
    lines.push(format!(
        "| Had a job cancelled after more than {} minutes with no runner | {} |",
        LONG_WAIT_MIN,
        of_all(
            tallies
                .iter()
                .filter(|t| t.gave_up().next().is_some())
                .count()
        )
    ));
    lines.push(String::new());

    lines.push(
        "**Runner wait in the queue:** from GitHub creating a job to a runner starting it, \
         in the same merge groups"
            .into(),
    );
    lines.push(String::new());
    lines.push(format!(
        "| Runners | Jobs | Median | p90 | p90 likely between | Over 2 min | Over {} min | \
         Cancelled after {} min with no runner |",
        LONG_WAIT_MIN, LONG_WAIT_MIN
    ));
    lines.push("|---|---|---|---|---|---|---|---|".into());
    for (at, of) in rows(&pools).iter().enumerate() {
        let units: Vec<Unit> = tallies
            .iter()
            .map(|t| Unit {
                weight: 1.0,
                waits: of.waits(t),
            })
            .collect();
        let waits: Vec<f64> = units.iter().flat_map(|u| u.waits.iter().copied()).collect();
        let gave_up: usize = tallies
            .iter()
            .map(|t| t.gave_up().filter(|(p, _)| of.has(p)).count())
            .sum();
        let mut rng = Rng::new(i.seed.wrapping_add(1 + at as u64));
        let p90 = percentile(&waits, 0.9);
        lines.push(format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            of.words(),
            count(waits.len()),
            min_words(percentile(&waits, 0.5)),
            min_words(p90),
            narrowed(p90_range(&[units], &mut rng), p90, read, i.plan.built),
            over(&waits, 2.0),
            over(&waits, LONG_WAIT_MIN),
            gave_up
        ));
    }
    lines.push(String::new());
    let waited: f64 = tallies
        .iter()
        .flat_map(|t| t.waits.values().flatten())
        .sum();
    let ran: f64 = tallies.iter().map(Tally::minutes).sum();
    let lost: f64 = tallies.iter().flat_map(|t| t.gave_up().map(|g| *g.1)).sum();
    let mut sum = format!(
        "These jobs waited {} minutes for a runner and ran for {}",
        whole(waited),
        whole(ran)
    );
    if ran > 0.0 {
        sum += &format!(
            ": {} minutes of waiting for each minute of work",
            pystr::format_fixed(waited / ran, 2)
        );
    }
    lines.push(format!(
        "{}. The jobs cancelled after more than {} minutes with no runner had waited another \
         {} minutes.",
        sum,
        LONG_WAIT_MIN,
        whole(lost)
    ));
    lines.push(String::new());
}

/// The fewest jobs read that earn a trigger its own row in a wait table.
pub const MIN_JOBS: usize = 30;

fn sample_part(i: &Input, lines: &mut Vec<String>) {
    let strata = &i.plan.strata;
    let ran_a_job = i.runs.iter().filter(|r| !r.skipped()).count();
    let read: usize = strata.iter().map(|s| s.picked.len()).sum();
    if read == 0 {
        lines.push("**Runner time:** no run started a job in this window".into());
        lines.push(String::new());
        return;
    }
    let tallies: HashMap<usize, Tally> = strata
        .iter()
        .flat_map(|s| s.picked.iter())
        .map(|&at| {
            let jobs = i.jobs.get(&i.runs[at].id);
            (at, Tally::of(jobs.into_iter().flatten()))
        })
        .collect();
    let pools: BTreeSet<Pool> = tallies
        .values()
        .flat_map(|t| t.waits.keys())
        .copied()
        .collect();

    lines.push(format!(
        "**Runner wait, every run:** the jobs of {} runs, sampled from the {} that did not \
         end as skipped and weighted back to all of them",
        count(read),
        count(ran_a_job)
    ));
    lines.push(String::new());
    lines.push("| Runners | Started by | Jobs read | Median | p90 | p90 likely between |".into());
    lines.push("|---|---|---|---|---|---|".into());
    let mut row = 0u64;
    for os in [Os::Linux, Os::Mac, Os::Windows] {
        let of = Of::Os(os);
        if !pools.iter().any(|p| of.has(p)) {
            continue;
        }
        let mut read_by: BTreeMap<&str, usize> = BTreeMap::new();
        for (at, t) in &tallies {
            *read_by.entry(&i.runs[*at].event).or_insert(0) += of.waits(t).len();
        }
        let mut events: Vec<(&str, usize)> = read_by
            .into_iter()
            .filter(|(_, n)| *n >= MIN_JOBS)
            .collect();
        events.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let every = std::iter::once(None);
        for event in every.chain(events.iter().map(|e| Some(e.0))) {
            let units: Vec<Vec<Unit>> = strata
                .iter()
                .map(|s| {
                    let weight = s.all.len() as f64 / s.picked.len().max(1) as f64;
                    s.picked
                        .iter()
                        .map(|at| Unit {
                            weight,
                            waits: match event {
                                Some(e) if i.runs[*at].event != e => Vec::new(),
                                _ => of.waits(&tallies[at]),
                            },
                        })
                        .collect()
                })
                .collect();
            let pairs: Vec<(f64, f64)> = units
                .iter()
                .flatten()
                .flat_map(|u| u.waits.iter().map(move |w| (*w, u.weight)))
                .collect();
            row += 1;
            let mut rng = Rng::new(i.seed.wrapping_add(1000 + row));
            lines.push(format!(
                "| {} | {} | {} | {} | {} | {} |",
                of.words(),
                event.map_or("every run".into(), tick),
                count(pairs.len()),
                min_words(weighted_percentile(&pairs, 0.5)),
                min_words(weighted_percentile(&pairs, 0.9)),
                between(p90_range(&units, &mut rng))
            ));
        }
    }
    lines.push(String::new());

    let total = |value: &dyn Fn(usize) -> f64| estimate(strata, value);
    let of_pool = |p: Pool| total(&|at| tallies[&at].ran.get(&p).copied().unwrap_or(0.0));
    let price = |t: &Tally| -> f64 {
        let priced = t.ran.iter().filter_map(|(p, m)| Some(p.list_price()? * m));
        priced.sum()
    };
    let all = total(&|at| tallies[&at].minutes());
    let cost = total(&|at| price(&tallies[&at]));
    let jobs = total(&|at| tallies[&at].taken() as f64);
    let mut by_pool: Vec<(Pool, Estimate)> = pools.iter().map(|p| (*p, of_pool(*p))).collect();
    by_pool.sort_by(|a, b| b.1.total.total_cmp(&a.1.total).then(a.0.cmp(&b.0)));

    lines.push(
        "**Runner time:** minutes jobs spent on runners, estimated from the same sample; \
         \u{b1} is the range the real figure is in 19 times in 20"
            .into(),
    );
    lines.push(String::new());
    lines.push(
        "| Runners | Minutes | \u{b1} | Per merged PR | Per merge by people and agents | \
         At list price |"
            .into(),
    );
    lines.push("|---|---|---|---|---|---|".into());
    let time_row = |name: String, e: &Estimate, cost: Option<f64>| {
        format!(
            "| {} | {} | {} | {} | {} | {} |",
            name,
            whole(e.total),
            give_or_take(e),
            each(e.total, i.merged),
            each(e.total, i.by_people),
            cost.map_or(DASH.into(), |c| format!("${}", whole(c)))
        )
    };
    for (p, e) in &by_pool {
        lines.push(time_row(
            p.words(),
            e,
            p.list_price().map(|rate| rate * e.total),
        ));
    }
    lines.push(time_row("All runners".into(), &all, Some(cost.total)));
    lines.push(String::new());
    lines.push("| | |".into());
    lines.push("|---|---|".into());
    lines.push(format!(
        "| Jobs a runner took | about {} ({}), {} per merged pull request |",
        whole(jobs.total),
        give_or_take(&jobs),
        each(jobs.total, i.merged)
    ));
    lines.push(format!(
        "| List price of the hosted minutes | ${} ({}) |",
        whole(cost.total),
        give_or_take(&cost)
    ));
    lines.push(format!(
        "| List price per merged pull request | {} |",
        dollars(cost.total, i.merged)
    ));
    lines.push(format!(
        "| List price per merge by people and agents | {} |",
        dollars(cost.total, i.by_people)
    ));
    lines.push(String::new());

    let mut by_event: Vec<(&str, Estimate)> = busiest(i.runs, |r| &r.event)
        .into_iter()
        .map(|(event, _, _)| {
            let of = |at: usize| match i.runs[at].event == event {
                true => tallies[&at].minutes(),
                false => 0.0,
            };
            (event, total(&of))
        })
        .filter(|(_, e)| e.total > 0.0)
        .collect();
    by_event.sort_by(|a, b| b.1.total.total_cmp(&a.1.total).then(a.0.cmp(b.0)));
    lines.push("| Started by | Minutes | \u{b1} | Share |".into());
    lines.push("|---|---|---|---|".into());
    for (event, e) in &by_event {
        lines.push(format!(
            "| {} | {} | {} | {} |",
            tick(event),
            whole(e.total),
            give_or_take(e),
            share(e.total, all.total)
        ));
    }
    lines.push(String::new());
}

fn notes(i: &Input, lines: &mut Vec<String>) {
    let strata = i.plan.strata.len();
    lines.push("**How to read this**".into());
    lines.push(String::new());
    for note in [
        "Workflow runs are counted from GitHub's list of every run created in the window. \
         A run that ended as skipped started no job and used no runner."
            .to_string(),
        "A wait runs from GitHub creating a job to a runner starting it. GitHub creates a \
         job once the jobs it needs are done, so time blocked on another job is not wait; \
         time held by a concurrency group or an approval is, because GitHub does not tell \
         them apart."
            .to_string(),
        format!(
            "A job cancelled before any runner took it is in no wait and no runner time. \
             Most were cancelled the moment GitHub created them, with their run; the ones \
             cancelled after more than {} minutes are counted beside the waits, and a pool \
             that has many is slower than its waits say.",
            LONG_WAIT_MIN
        ),
        "A run that was re-run is read as its last attempt only.".to_string(),
        format!(
            "The merge groups and the runs read are picked at random, seeded from the \
             repository and the window, so the same question gives the same figures. \
             Runs are picked workflow by workflow ({} strata here), more from the ones \
             that hold more wall-clock time. `--groups` and `--sample` read more and \
             narrow every range.",
            strata
        ),
        "\"p90 likely between\" is where the p90 falls 9 times in 10 when the sample is \
         drawn again from itself, whole merge groups or runs at a time. For the queue it \
         is narrowed for the share of merge groups read, and gone when all were."
            .to_string(),
        "List price is what GitHub charges a private repository for its standard hosted \
         runners ($0.006 a minute on Linux, $0.062 on Mac, $0.010 on Windows, read on \
         16 December 2026). A public repository is not charged, and the repository's own \
         runners have no list price."
            .to_string(),
        "Per merge figures divide everything the window ran, releases and schedules \
         included, by the pull requests that merged in it."
            .to_string(),
    ] {
        lines.push(format!("- {}", note));
    }
}

/// `report`: the Markdown `--runners` prints.
pub fn report(i: &Input) -> String {
    let stamp = |t: i64| pytime::format(t * 1_000_000, "%Y-%m-%d %H:%M");
    let mut lines = vec![
        format!(
            "### Runs and runners, {}, {} to {} UTC",
            i.repo,
            stamp(i.since),
            stamp(i.until)
        ),
        String::new(),
    ];
    runs_part(i, &mut lines);
    queue_part(i, &mut lines);
    sample_part(i, &mut lines);
    notes(i, &mut lines);
    lines.join("\n") + "\n"
}

#[cfg(test)]
#[path = "runners_tests.rs"]
mod tests;
