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

//! Bazel queries (query.go) and the dependency map (rdepsmap.go, #2465).
//!
//! Answering "which tests depend on these packages?" live means a cold
//! `bazel query`: minutes on a fresh runner. The answer only changes when
//! main changes, so a push to main computes it once and saves it keyed by
//! that commit; a PR's plan looks the answer up in that map. A package the
//! map has never seen falls back to the live query, and a new test in a
//! changed package is caught by selecting any unit whose package contains a
//! changed package (see the engine).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::Serialize;
use unitfile::gocompat::exec::{self, Cmd, Ctx, ExecError, Io};
use unitfile::gocompat::json::{self, Dec};
use unitfile::gocompat::oserr;
use unitfile::gocompat::quote::quote;

use crate::{check_global_impact, check_global_impact_with, QueryRunner, RevGraph};

/// Bumped whenever the map's meaning changes.
pub const RDEPS_MAP_SCHEMA: i64 = 1;

/// Which non-manual tests transitively depend on each main-repo package, at
/// one commit.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RdepsMap {
    pub schema: i64,
    pub commit: String,
    /// Every main-repo package at commit; None is Go's nil slice.
    pub packages: Option<Vec<String>>,
    /// Package ("apps/x") to the tests that depend on it; packages with no
    /// dependent test are absent.
    pub tests: Option<BTreeMap<String, Vec<String>>>,
    /// Unit name to every main-repo package its targets reach: its own
    /// test_targets, and the non-manual tests under its own packages (the
    /// ones the per-package rule would also wake it for). `tests` cannot
    /// answer this: it holds no manual tests (every Swift test is manual)
    /// and no build-only targets such as app bundles. Written for macOS units
    /// only before per-file selection; a planner that predates that reads it
    /// for macOS units only. A unit that is absent is matched the old way, by
    /// its packages. Optional, so the schema stays 1.
    pub unit_packages: Option<BTreeMap<String, Vec<String>>>,
    /// Every main-repo source file at commit ("a/b/c.txt"): every file some
    /// target names. Lets the planner tell a changed file Bazel reads from
    /// one it does not, and an existing file from a new one. Optional.
    pub files: Option<Vec<String>>,
    /// Unit name to every main-repo source file the targets in
    /// `unit_packages` reach. With `files`, the planner wakes a unit for a
    /// changed source file only when the unit reads it, not for any change
    /// in the same package. Optional, so the schema stays 1.
    pub unit_files: Option<BTreeMap<String, Vec<String>>>,
    /// Every main-repo target ("//a/b:c") a Go dependency reaches: walking
    /// from each node in a repository go_deps makes, through any edge (a
    /// patch's `@@//` label, rules_go's nogo, another hub). A Go lockfile
    /// change rewrites only those repositories, so a new path it opens into
    /// this repository ends in one of these. None when it was not computed
    /// (an older map, or MODULE.bazel could not be read): Go lockfile users
    /// are then planned the broad way. Optional, so the schema stays 1.
    pub go_deps_reach: Option<Vec<String>>,
}

/// `lines[...]` of a string, each trimmed, empty ones dropped.
pub fn non_empty_lines(s: &str) -> Vec<String> {
    s.split('\n')
        .map(exec::go_trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

/// The final n lines of s.
pub fn last_lines(s: &str, n: usize) -> String {
    let lines: Vec<&str> = s.trim_end_matches('\n').split('\n').collect();
    let start = lines.len().saturating_sub(n);
    lines[start..].join("\n")
}

/// The query that finds every test affected by a set of packages. Manual
/// tests are excluded (an explicit target ignores the manual tag), and `:*`
/// is used instead of `:all` so tests that read a package's files count.
pub fn build_test_rdeps_query(packages: &[String]) -> String {
    let targets: Vec<String> = packages
        .iter()
        .map(|p| format!("{}:*", p.strip_suffix(":all").unwrap_or(p)))
        .collect();
    format!(
        "kind(\".*_test|.*_suite|service_test\", rdeps(//..., set({}))) except attr(tags, \"manual\", //...)",
        targets.join(" ")
    )
}

/// The ERROR lines of a --keep_going query that are not confined to an
/// external repo. Unrecognised lines count as internal.
pub fn internal_query_errors(stderr: &str, repo_root: &str) -> Vec<String> {
    let mut bad = Vec::new();
    for line in stderr.split('\n') {
        let Some(msg) = exec::go_trim(line).strip_prefix("ERROR: ") else {
            continue;
        };
        if msg.starts_with("Evaluation of query") && msg.contains("errors were encountered") {
            continue;
        }
        if msg.starts_with('/') {
            let root = format!("{}/", repo_root.strip_suffix('/').unwrap_or(repo_root));
            if repo_root.is_empty() || msg.starts_with(&root) {
                bad.push(line.to_string());
            }
        } else if msg.contains("'//") || msg.contains(" //") {
            bad.push(line.to_string());
        } else if msg.contains("'@") {
        } else {
            bad.push(line.to_string());
        }
    }
    bad
}

fn bazel(repo_root: &str, args: &[&str]) -> Cmd {
    let mut c = Cmd::new("bazel", args);
    c.dir = repo_root.to_string();
    c.stdout = Io::Capture;
    c.stderr = Io::Capture;
    c
}

fn labels(stdout: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(stdout);
    let mut out: Vec<String> = exec::go_trim(&text)
        .split('\n')
        .map(exec::go_trim)
        .filter(|l| !l.is_empty() && l.starts_with("//"))
        .map(String::from)
        .collect();
    out.sort();
    out
}

/// Runs real `bazel query` commands.
pub struct BazelQueryRunner<'a> {
    pub ctx: &'a Ctx,
}

impl QueryRunner for BazelQueryRunner<'_> {
    fn query_test_rdeps(
        &self,
        repo_root: &str,
        packages: &[String],
    ) -> Result<Vec<String>, String> {
        if packages.is_empty() {
            return Ok(Vec::new());
        }
        let expr = build_test_rdeps_query(packages);
        let c = bazel(
            repo_root,
            &["query", &expr, "--output=label", "--keep_going"],
        );
        let (r, out) = exec::run(&c, self.ctx);
        if let Err(e) = r {
            let stderr = String::from_utf8_lossy(&out.stderr);
            if e == ExecError::ExitCode(3) {
                let bad = internal_query_errors(&stderr, repo_root);
                if !bad.is_empty() {
                    return Err(format!(
                        "bazel query was partial and some errors are in this repo, so tests may be missing: {}",
                        bad.join("\n")
                    ));
                }
            } else {
                return Err(format!(
                    "bazel query failed: {e}: {}",
                    last_lines(&stderr, 15)
                ));
            }
        }
        Ok(labels(&out.stdout))
    }

    fn query_reaching(
        &self,
        repo_root: &str,
        from: &[String],
        to: &[String],
    ) -> Result<Vec<String>, String> {
        if from.is_empty() || to.is_empty() {
            return Ok(Vec::new());
        }
        // Strict: no --keep_going, so a package or repository that fails to
        // load anywhere in the closure is an error (a path through it could
        // be the one that reaches), never a short answer.
        let ctx = self.ctx.capped_secs(REACHING_QUERY_TIMEOUT_SECS);
        let expr = reaching_query(from, to);
        let stdout = strict_query(&ctx, repo_root, &expr, &["--output=label"])?;
        reaching_packages(&stdout)
    }
}

/// The packages of query_reaching's output, one `//pkg:name` label a line.
/// Any other non-empty line is an error, never skipped: output in another
/// form (`@@//a:b` under --consistent_labels, say) would otherwise read as
/// "nothing reaches" and leave out every widened package.
pub(crate) fn reaching_packages(stdout: &str) -> Result<Vec<String>, String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    for l in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match l.strip_prefix("//").and_then(|r| r.split_once(':')) {
            Some((pkg, name)) if !pkg.starts_with('/') && !name.is_empty() => {
                out.insert(pkg.to_string());
            }
            _ => {
                return Err(format!(
                    "the query printed {}, which is not a main-repository label",
                    quote(l)
                ))
            }
        }
    }
    Ok(out.into_iter().collect())
}

/// How long scope_widening's query may take before the widening is kept
/// whole. It runs on the planner's own deadline too; this keeps a slow one
/// from using up the time the rest of the plan needs.
pub const REACHING_QUERY_TIMEOUT_SECS: i64 = 120;

/// The query behind QueryRunner::query_reaching: the targets of the `from`
/// packages that depend, through any edge bazel query sees, on a target of
/// the `to` packages (both "a/b", "" for the root). `deps($w)` bounds the
/// universe to what `from` depends on, which is every path that can matter,
/// so nothing outside is loaded. `:*` takes in file targets on both ends,
/// as build_test_rdeps_query does.
pub fn reaching_query(from: &[String], to: &[String]) -> String {
    let set = |pkgs: &[String]| {
        pkgs.iter()
            .map(|p| format!("//{p}:*"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    format!(
        "let w = set({}) in $w intersect rdeps(deps($w), set({}))",
        set(from),
        set(to)
    )
}

/// What scope_widening decided: the widening's files to plan, and what it
/// did, for the log ("" when there was nothing to decide).
#[derive(Debug, Clone, PartialEq)]
pub struct Scoped {
    pub files: Vec<String>,
    pub note: String,
}

/// Leaves out of a BuildFiles widening (`files`) the packages whose BUILD
/// file changed in between (`prunable`, from widening_for_scoped) when none
/// of their targets reaches this change's own packages at the head.
///
/// Why that is sound. The older map holds every dependency edge that existed
/// at its commit. An edge it lacks comes out of a target whose rules changed
/// since then: one in a package the widening names, or one this change
/// itself rewrote (which is planned as its own change). Take a test that
/// reaches this change at the head and the first edge on its path the map
/// lacks, out of a target `x` in widened package `W`. Up to `x` the path is
/// all edges the map has, so the map lists the test among those that reach
/// `W`; and from `x` on the path reaches this change, so `x` is in what the
/// query returns and `W` is kept. A widened package none of whose targets
/// reaches the change can hold no such `x`, and planning it adds only tests
/// of the commits in between, which are theirs to test. The packages a
/// changed .bzl or lockfile brings in are never in `prunable`: bazel query
/// follows neither a load nor a hub's repositories, so it cannot answer for
/// them. (This generalises go_users_unneeded, which leaves out a Go
/// lockfile's users by the same argument, from what the map records.)
///
/// Kept whole when this change's own files hold a .bzl or a lockfile (whose
/// reach is by loads and hubs, which no query here sees), when they resolve
/// to no package, and when the query fails or times out.
pub fn scope_widening(
    runner: &dyn QueryRunner,
    repo_root: &str,
    files: Vec<String>,
    prunable: &[String],
    own: &[String],
) -> Scoped {
    let keep = |files: Vec<String>, why: String| Scoped {
        files,
        note: format!("; it keeps every one of them, since {why}"),
    };
    if prunable.is_empty() {
        return Scoped {
            files,
            note: String::new(),
        };
    }
    if let Some(f) = own
        .iter()
        .find(|f| base_name(f).ends_with(".bzl") || is_lockfile(f))
    {
        return keep(
            files,
            format!("this change's own {f} reaches by loads or a hub, which bazel query does not follow"),
        );
    }
    // What the engine plans as changed: the packages of the change's own
    // files, and the users of a scoped toolchain it touches (step 3b).
    let toolchain_users = match crate::scoped_toolchain_packages(repo_root, own) {
        Ok(p) => p,
        Err(e) => {
            return keep(
                files,
                format!("the users of the toolchain this change touches could not be listed ({e})"),
            )
        }
    };
    let own_pkgs: BTreeSet<String> = crate::resolve_packages(repo_root, own)
        .iter()
        .chain(&toolchain_users)
        .map(|p| {
            let p = p.strip_prefix("//").unwrap_or(p);
            p.strip_suffix(":all").unwrap_or(p).to_string()
        })
        .collect();
    let own_pkgs: Vec<String> = own_pkgs.into_iter().collect();
    if own_pkgs.is_empty() {
        return keep(
            files,
            "this change's own files are in no package".to_string(),
        );
    }
    let widened: Vec<String> = {
        let s: BTreeSet<String> = prunable.iter().map(|f| parent_dir(f).to_string()).collect();
        s.into_iter().collect()
    };
    let reaching: BTreeSet<String> = match runner.query_reaching(repo_root, &widened, &own_pkgs) {
        Ok(r) => r.into_iter().collect(),
        Err(e) => {
            return keep(
                files,
                format!(
                    "which of them reach this change could not be told ({})",
                    query_error_line(&e)
                ),
            )
        }
    };
    let dropped: Vec<&String> = prunable
        .iter()
        .filter(|f| !reaching.contains(parent_dir(f)))
        .collect();
    if dropped.is_empty() {
        return Scoped {
            files,
            note: format!(
                "; every package whose BUILD file changed has a target that depends on this change at the head, so it keeps them ({})",
                widened.join(", ")
            ),
        };
    }
    let shown: Vec<&str> = dropped.iter().take(8).map(|f| parent_dir(f)).collect();
    let more = if dropped.len() > 8 {
        format!(" and {} more", dropped.len() - 8)
    } else {
        String::new()
    };
    let kept: Vec<String> = files
        .into_iter()
        .filter(|f| !dropped.contains(&f))
        .collect();
    Scoped {
        files: kept,
        note: format!(
            "; it leaves out {} of them ({}{more}): only their BUILD files changed, and none of their targets depends on this change at the head, so no test can reach this change through an edge the map lacks there",
            dropped.len(),
            shown.join(", ")
        ),
    }
}

/// One line of a failed query's message for the log: Bazel's first ERROR
/// line when there is one (the rest is progress output), else the first
/// line, either cut to 300 characters.
pub(crate) fn query_error_line(e: &str) -> String {
    let line = e
        .lines()
        .find_map(|l| l.find("ERROR: ").map(|i| &l[i..]))
        .or_else(|| e.lines().next())
        .unwrap_or("")
        .trim();
    match line.char_indices().nth(300) {
        Some((i, _)) => format!("{}...", &line[..i]),
        None => line.to_string(),
    }
}

/// The filter for every test CI runs on its own; it must match
/// [`build_test_rdeps_query`].
pub const TEST_UNIVERSE_EXPR: &str =
    r#"kind(".*_test|.*_suite|service_test", //...) except attr(tags, "manual", //...)"#;

fn strict_query(ctx: &Ctx, repo_root: &str, expr: &str, flags: &[&str]) -> Result<String, String> {
    let mut args = vec!["query", expr];
    args.extend_from_slice(flags);
    let c = bazel(repo_root, &args);
    let (r, out) = exec::run(&c, ctx);
    if let Err(e) = r {
        return Err(format!(
            "bazel query {} failed: {e}: {}",
            quote(expr),
            last_lines(&String::from_utf8_lossy(&out.stderr), 15)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Whether a unit runs on a macOS runner (defs.bzl's needs_emulator check
/// uses the same prefixes).
pub fn is_mac_runner(runner: &str) -> bool {
    runner.starts_with("macos") || runner.starts_with("xcode")
}

/// A target pattern that names more than one target.
fn is_wildcard(label: &str) -> bool {
    label.ends_with("/...")
        || label.ends_with(":all")
        || label.ends_with(":*")
        || label.ends_with(":all-targets")
}

/// The packages each macOS unit's targets reach. `roots` maps a unit to the
/// labels its targets expand to; a unit with a root missing from the graph is
/// left out (so it is matched the old way) rather than given a short list.
pub fn compute_unit_packages(
    roots: &BTreeMap<String, Vec<String>>,
    edges: &HashMap<String, Vec<String>>,
) -> BTreeMap<String, Vec<String>> {
    compute_unit_reach(roots, edges, &HashSet::new()).0
}

/// What each unit's targets reach: the main-repo packages, and the main-repo
/// source files (the nodes whose path is in `files`). `roots` maps a unit to
/// the labels its targets expand to; a unit with a root missing from the
/// graph is left out of both (so it is matched the old way) rather than
/// given a short list.
pub fn compute_unit_reach(
    roots: &BTreeMap<String, Vec<String>>,
    edges: &HashMap<String, Vec<String>>,
    files: &HashSet<String>,
) -> (BTreeMap<String, Vec<String>>, BTreeMap<String, Vec<String>>) {
    let mut out_pkgs = BTreeMap::new();
    let mut out_files = BTreeMap::new();
    'unit: for (unit, labels) in roots {
        if labels.is_empty() {
            continue;
        }
        let mut pkgs: BTreeSet<String> = BTreeSet::new();
        let mut srcs: BTreeSet<String> = BTreeSet::new();
        let mut seen: HashSet<&str> = HashSet::new();
        let mut stack: Vec<&str> = Vec::new();
        for l in labels {
            if !edges.contains_key(l.as_str()) {
                continue 'unit;
            }
            if seen.insert(l.as_str()) {
                stack.push(l.as_str());
            }
        }
        while let Some(n) = stack.pop() {
            if let Some(pkg) = main_repo_package(n) {
                pkgs.insert(pkg);
            }
            if let Some(path) = main_repo_label(n).map(|l| label_path(&l)) {
                if files.contains(&path) {
                    srcs.insert(path);
                }
            }
            if let Some(deps) = edges.get(n) {
                for d in deps {
                    if seen.insert(d.as_str()) {
                        stack.push(d.as_str());
                    }
                }
            }
        }
        out_pkgs.insert(unit.clone(), pkgs.into_iter().collect());
        out_files.insert(unit.clone(), srcs.into_iter().collect());
    }
    (out_pkgs, out_files)
}

/// The repository path of a main-repo label: "//a/b:c/d.txt" is
/// "a/b/c/d.txt", "//:x" is "x".
pub fn label_path(label: &str) -> String {
    let rest = label.strip_prefix("//").unwrap_or(label);
    match rest.split_once(':') {
        Some(("", name)) => name.to_string(),
        Some((pkg, name)) => format!("{pkg}/{name}"),
        None => rest.to_string(),
    }
}

/// The non-manual tests a unit's own packages hold: each test in `tests`
/// whose package is one of `homes` or under one. The per-package rule wakes
/// a unit for any of them, so its reach counts them too. The root package
/// is never a home here: every test is under it.
pub(crate) fn home_tests(homes: &[String], tests: &[String]) -> Vec<String> {
    tests
        .iter()
        .filter(|t| {
            let Some(pkg) = main_repo_package(t) else {
                return false;
            };
            homes
                .iter()
                .filter(|h| !h.is_empty())
                .any(|h| pkg == *h || pkg.starts_with(&format!("{h}/")))
        })
        .cloned()
        .collect()
}

/// The packages a unit treats as its own: the one it is declared in, and
/// every package its test_targets name (see the engine's unit matching).
pub fn unit_home_packages(package: &str, test_targets: &[String]) -> Vec<String> {
    let mut out = vec![package.to_string()];
    for t in test_targets {
        let Some(rest) = t.strip_prefix("//") else {
            continue;
        };
        let pkg = rest.split(':').next().unwrap_or("");
        let pkg = pkg.strip_suffix("/...").unwrap_or(pkg);
        if pkg.is_empty() || pkg == "..." || out.iter().any(|p| p == pkg) {
            continue;
        }
        out.push(pkg.to_string());
    }
    out
}

/// What each unit's targets reach, from strict queries: the packages, and
/// with `files` the source files. With `mac_only`, only macOS units and only
/// their own test_targets (what the map held before per-file selection).
/// Otherwise every unit, and each one's roots also take the non-manual
/// `tests` under its own packages.
fn build_unit_reach(
    ctx: &Ctx,
    repo_root: &str,
    tests: &[String],
    files: &HashSet<String>,
    mac_only: bool,
) -> Result<(BTreeMap<String, Vec<String>>, BTreeMap<String, Vec<String>>), String> {
    let units: Vec<unitfile::Unit> = unitfile::discover(repo_root)?
        .into_iter()
        .filter(|u| (!mac_only || is_mac_runner(&u.runner)) && !u.test_targets.is_empty())
        .collect();
    if units.is_empty() {
        return Ok((BTreeMap::new(), BTreeMap::new()));
    }
    let mut roots: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut all: Vec<String> = Vec::new();
    for u in &units {
        let mut labels: Vec<String> = Vec::new();
        for t in &u.test_targets {
            if is_wildcard(t) {
                let out = strict_query(ctx, repo_root, t, &["--output=label"])?;
                labels.extend(non_empty_lines(&out));
            } else {
                labels.push(t.clone());
            }
        }
        if !mac_only {
            labels.extend(home_tests(
                &unit_home_packages(&u.package, &u.test_targets),
                tests,
            ));
        }
        labels.sort();
        labels.dedup();
        all.extend(labels.iter().cloned());
        roots.insert(u.name.clone(), labels);
    }
    all.sort();
    all.dedup();
    let dot = strict_query(
        ctx,
        repo_root,
        &format!("deps(set({}))", all.join(" ")),
        &[
            "--output=graph",
            "--graph:factored=false",
            "--graph:node_limit=-1",
        ],
    )?;
    let edges = parse_graph_edges(&dot)?;
    Ok(compute_unit_reach(&roots, &edges, files))
}

/// Every main-repo source file, as repository paths.
fn source_files(ctx: &Ctx, repo_root: &str) -> Result<Vec<String>, String> {
    let out = strict_query(
        ctx,
        repo_root,
        "kind('source file', //...:*)",
        &["--output=label"],
    )?;
    let mut files: Vec<String> = non_empty_lines(&out)
        .iter()
        .filter_map(|l| main_repo_label(l))
        .map(|l| label_path(&l))
        .collect();
    files.sort();
    files.dedup();
    Ok(files)
}

/// The packages `bazel query //... --output=package` printed. It prints the
/// root package as an empty line, which [`non_empty_lines`] drops, so it is
/// added back here whenever the repository has a root BUILD file; without it
/// the map would not know "//:all" and every root npm change would fall back
/// to the slow live query.
pub fn map_packages(repo_root: &str, stdout: &str) -> Vec<String> {
    let mut pkgs = non_empty_lines(stdout);
    let has_root = ["BUILD", "BUILD.bazel"]
        .iter()
        .any(|b| std::path::Path::new(repo_root).join(b).is_file());
    if has_root && !pkgs.iter().any(|p| p.is_empty()) {
        pkgs.insert(0, String::new());
    }
    pkgs
}

/// The strict queries behind the dependency map.
pub fn build_rdeps_map(ctx: &Ctx, repo_root: &str, commit: &str) -> Result<RdepsMap, String> {
    let tests = strict_query(ctx, repo_root, TEST_UNIVERSE_EXPR, &["--output=label"])?;
    let pkgs = strict_query(ctx, repo_root, "//...", &["--output=package"])?;
    let deps_expr = format!("deps({TEST_UNIVERSE_EXPR})");
    let dot = strict_query(
        ctx,
        repo_root,
        &deps_expr,
        &[
            "--output=graph",
            "--graph:factored=false",
            "--graph:node_limit=-1",
        ],
    )?;
    let edges = parse_graph_edges(&dot)?;
    let mut m = compute_rdeps_map(
        commit,
        &non_empty_lines(&tests),
        &edges,
        &map_packages(repo_root, &pkgs),
    );
    // Optional: without it, Go lockfile users are planned the broad way.
    m.go_deps_reach = unitfile::read_file(&format!("{repo_root}/MODULE.bazel"))
        .ok()
        .and_then(|b| go_deps_repo_names(&String::from_utf8_lossy(&b)))
        .map(|names| go_deps_reach(&edges, &names));
    // Optional: what every unit reaches, by package and by source file, for
    // per-file selection. If it cannot be computed, fall back to the macOS
    // units' packages alone (the rule before it), and if that fails too, Mac
    // units are matched the old way. Never let it cost the whole map, which
    // every plan's speed rests on.
    let all_tests = non_empty_lines(&tests);
    let per_file = source_files(ctx, repo_root).and_then(|files| {
        let set: HashSet<String> = files.iter().cloned().collect();
        build_unit_reach(ctx, repo_root, &all_tests, &set, false).map(|r| (files, r))
    });
    match per_file {
        Ok((files, (up, uf))) if !up.is_empty() && !files.is_empty() => {
            m.unit_packages = Some(up);
            m.unit_files = Some(uf);
            m.files = Some(files);
        }
        other => {
            if let Err(e) = &other {
                eprintln!(
                    "dependency map: no per-file unit reach ({e}); units use the per-package rule"
                );
            }
            m.unit_packages = match build_unit_reach(
                ctx,
                repo_root,
                &all_tests,
                &HashSet::new(),
                true,
            ) {
                Ok((up, _)) if !up.is_empty() => Some(up),
                Ok(_) => None,
                Err(e) => {
                    eprintln!("dependency map: no macOS unit packages ({e}); Mac units use the broad rule");
                    None
                }
            };
        }
    }
    Ok(m)
}

/// Reads `bazel query --output=graph --graph:factored=false` into an
/// adjacency list. Node-only lines register the node with no edges.
pub fn parse_graph_edges(dot: &str) -> Result<HashMap<String, Vec<String>>, String> {
    let mut edges: HashMap<String, Vec<String>> = HashMap::new();
    for raw in dot.split('\n') {
        // bufio.ScanLines drops a trailing \r.
        if raw.len() > 16 * 1024 * 1024 {
            return Err("bufio.Scanner: token too long".to_string());
        }
        let line = exec::go_trim(raw.strip_suffix('\r').unwrap_or(raw));
        if !line.starts_with('"') {
            continue;
        }
        if let Some((from, to)) = line.split_once("\" -> \"") {
            let from = from.strip_prefix('"').unwrap_or(from);
            let to = to.strip_suffix('"').unwrap_or(to);
            if from.contains("\\n") || to.contains("\\n") {
                return Err(format!(
                    "factored graph node {}; query must use --graph:factored=false",
                    quote(from)
                ));
            }
            edges
                .entry(from.to_string())
                .or_default()
                .push(to.to_string());
            continue;
        }
        let node = line.trim_matches('"');
        edges.entry(node.to_string()).or_default();
    }
    Ok(edges)
}

/// The names a main-repo label is printed under in `bazel query` without
/// --consistent_labels for the repositories go_deps makes that MODULE.bazel
/// brings into view (`use_repo(go_deps, ...)`, aliases included). The rest
/// print canonically, `@@<module>++go_deps+<name>`. None when MODULE.bazel
/// cannot be read, so a node is never wrongly taken to be no Go dependency.
pub fn go_deps_repo_names(module: &str) -> Option<BTreeSet<String>> {
    let calls = module_calls(module);
    let mut vars: BTreeSet<String> = BTreeSet::new();
    for c in calls.iter().filter(|c| c.callee == "use_extension") {
        let ext = c
            .args
            .get(1)
            .and_then(|(k, v)| if k.is_none() { string_value(v) } else { None });
        match (c.target.as_deref(), ext) {
            (Some(var), Some(e)) if e == "go_deps" => {
                vars.insert(var.to_string());
            }
            (_, Some(_)) => {}
            _ => return None,
        }
    }
    let mut names = BTreeSet::new();
    for c in calls.iter().filter(|c| c.callee == "use_repo") {
        let mut args = c.args.iter();
        let Some((None, var)) = args.next() else {
            return None;
        };
        if !vars.contains(var.trim()) {
            continue;
        }
        for (key, raw) in args {
            names.insert(key.clone().or_else(|| string_value(raw))?);
        }
    }
    Some(names)
}

/// Whether a graph node is in a repository go_deps makes, by its canonical
/// name or by a name MODULE.bazel gives it (see go_deps_repo_names).
fn is_go_deps_node(label: &str, names: &BTreeSet<String>) -> bool {
    if let Some(r) = label.strip_prefix("@@") {
        return r
            .split_once("//")
            .is_some_and(|(repo, _)| repo.contains("+go_deps+"));
    }
    label
        .strip_prefix('@')
        .and_then(|r| r.split_once("//"))
        .is_some_and(|(repo, _)| names.contains(repo))
}

/// A main-repo label as `//a/b:c`, or None.
fn main_repo_label(label: &str) -> Option<String> {
    let rest = ["@@//", "@//", "//"]
        .iter()
        .find_map(|p| label.strip_prefix(p))?;
    rest.contains(':').then(|| format!("//{rest}"))
}

/// Every main-repo target reachable from a node in a go_deps repository, in
/// the dependency graph (see RdepsMap::go_deps_reach).
pub fn go_deps_reach(
    edges: &HashMap<String, Vec<String>>,
    names: &BTreeSet<String>,
) -> Vec<String> {
    let mut stack: Vec<&str> = edges
        .keys()
        .map(|k| k.as_str())
        .filter(|k| is_go_deps_node(k, names))
        .collect();
    let mut seen: HashSet<&str> = stack.iter().copied().collect();
    let mut out = BTreeSet::new();
    while let Some(n) = stack.pop() {
        if let Some(l) = main_repo_label(n) {
            out.insert(l);
        }
        for d in edges.get(n).into_iter().flatten() {
            if seen.insert(d.as_str()) {
                stack.push(d.as_str());
            }
        }
    }
    out.into_iter().collect()
}

/// The package of a main-repo label ("//a/b:c" -> "a/b"), or None.
fn main_repo_package(label: &str) -> Option<String> {
    let mut label = label.to_string();
    for p in ["@@//", "@//"] {
        if let Some(rest) = label.strip_prefix(p) {
            label = format!("//{rest}");
        }
    }
    let rest = label.strip_prefix("//")?;
    rest.split_once(':').map(|(pkg, _)| pkg.to_string())
}

/// Walks each test's transitive deps (through external repos too) and
/// records it against every main-repo package it reaches.
pub fn compute_rdeps_map(
    commit: &str,
    tests: &[String],
    edges: &HashMap<String, Vec<String>>,
    packages: &[String],
) -> RdepsMap {
    let mut by_pkg: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for test in tests {
        let mut seen: HashSet<&str> = HashSet::new();
        seen.insert(test.as_str());
        let mut stack: Vec<&str> = vec![test.as_str()];
        while let Some(n) = stack.pop() {
            if let Some(pkg) = main_repo_package(n) {
                by_pkg.entry(pkg).or_default().insert(test.clone());
            }
            if let Some(deps) = edges.get(n) {
                for d in deps {
                    if seen.insert(d.as_str()) {
                        stack.push(d.as_str());
                    }
                }
            }
        }
    }
    let tests_map = by_pkg
        .into_iter()
        .map(|(k, v)| (k, v.into_iter().collect()))
        .collect();
    let mut pk: Vec<String> = packages.to_vec();
    pk.sort();
    RdepsMap {
        schema: RDEPS_MAP_SCHEMA,
        commit: commit.to_string(),
        packages: if pk.is_empty() { None } else { Some(pk) },
        tests: Some(tests_map),
        unit_packages: None,
        files: None,
        unit_files: None,
        go_deps_reach: None,
    }
}

impl RdepsMap {
    /// The tests that depend on the given packages ("//a/b:all"). None if
    /// any package is unknown to the map.
    pub fn lookup(&self, packages: &[String]) -> Option<Vec<String>> {
        let known: HashSet<&str> = self.packages.iter().flatten().map(|s| s.as_str()).collect();
        let mut set = BTreeSet::new();
        for p in packages {
            let p = p.strip_prefix("//").unwrap_or(p);
            let pkg = p.strip_suffix(":all").unwrap_or(p);
            if !known.contains(pkg) {
                return None;
            }
            if let Some(ts) = self.tests.as_ref().and_then(|t| t.get(pkg)) {
                set.extend(ts.iter().cloned());
            }
        }
        Some(set.into_iter().collect())
    }
}

fn decode_map(data: &[u8]) -> Result<RdepsMap, String> {
    let v = json::parse(data)?;
    let mut m = RdepsMap::default();
    let mut d = Dec::new();
    d.object(
        &v,
        "RdepsMap",
        "main.RdepsMap",
        &[
            "schema",
            "commit",
            "packages",
            "tests",
            "unit_packages",
            "files",
            "unit_files",
            "go_deps_reach",
        ],
        |d, name, x| match name {
            "schema" => d.int(x, &mut m.schema),
            "commit" => d.string(x, &mut m.commit),
            "packages" => d.strings(x, &mut m.packages),
            "unit_packages" => d.strings_map(x, &mut m.unit_packages),
            "files" => d.strings(x, &mut m.files),
            "unit_files" => d.strings_map(x, &mut m.unit_files),
            "go_deps_reach" => d.strings(x, &mut m.go_deps_reach),
            _ => d.strings_map(x, &mut m.tests),
        },
    );
    d.finish().map(|_| m)
}

/// Reads a map and checks it describes `want_commit`. A missing file is
/// Ok(None); every other problem is the reason it cannot be used.
pub fn load_rdeps_map(p: &str, want_commit: &str) -> Result<Option<RdepsMap>, String> {
    let data = match unitfile::read_file(p) {
        Ok(d) => d,
        Err((e, msg)) => {
            if oserr::is_not_exist(&e) {
                return Ok(None);
            }
            return Err(msg);
        }
    };
    let m = decode_map(&data).map_err(|e| format!("parse {p}: {e}"))?;
    if m.schema != RDEPS_MAP_SCHEMA {
        return Err(format!("map schema {}, want {RDEPS_MAP_SCHEMA}", m.schema));
    }
    if want_commit.is_empty() || m.commit != want_commit {
        return Err(format!(
            "map is for commit {}, diff base is {}",
            quote(&m.commit),
            quote(want_commit)
        ));
    }
    if m.packages.as_ref().map(|p| p.is_empty()).unwrap_or(true) {
        return Err("map lists no packages".to_string());
    }
    Ok(Some(m))
}

/// The commit a map file was computed at, or "" if it is missing or
/// unreadable.
pub fn peek_rdeps_map_commit(p: &str) -> String {
    let Ok(data) = unitfile::read_file(p) else {
        return String::new();
    };
    let Ok(v) = json::parse(&data) else {
        return String::new();
    };
    let mut commit = String::new();
    let mut d = Dec::new();
    d.object(
        &v,
        "",
        "struct { Commit string \"json:\\\"commit\\\"\" }",
        &["commit"],
        |d, _, x| d.string(x, &mut commit),
    );
    if d.finish().is_err() {
        return String::new();
    }
    commit
}

/// What the commits between an older map and the diff base mean for planning
/// against that map. The map records which tests reach each package, and only
/// the build graph decides that: what the commits in between did to file
/// contents is theirs to test, in their own queue run, not this change's.
#[derive(Debug, Clone, PartialEq)]
pub enum Widening {
    /// Nothing in between changed the build graph, so for this change the old
    /// map answers as the base's own map would: plan the change's own files.
    None,
    /// What changed in between can only have rewritten the rules of these
    /// files' packages: the BUILD and .bzl files that changed, and the BUILD
    /// files that load a .bzl file that changed. A test that reaches the change through
    /// an edge one of them added reaches that package over edges the old map
    /// already has, so planning the change plus these files is enough.
    BuildFiles(Vec<String>),
    /// Something changed in between whose reach no file list bounds (a file
    /// MODULE.bazel reads, a .bzl it loads, a lockfile whose users cannot be
    /// listed), so plan everything changed since the map. The string says
    /// what, for the log.
    Full(String),
    /// A changed .bzl rewrote the rules of a root config file without the
    /// file itself changing (the root BUILD, or a non-inert tools/ package,
    /// loads it). That is a root config change in between, so, as for one,
    /// the older map is not used. The string says what, for the log.
    RootRewritten(String),
}

/// Files, by name, whose change can rewrite rules anywhere without a BUILD
/// or .bzl file changing.
const GRAPH_WIDE_FILES: &[&str] = &[
    ".bazelignore",
    "REPO.bazel",
    "WORKSPACE",
    "WORKSPACE.bazel",
    "WORKSPACE.bzlmod",
];

/// Lockfiles, by name: a module extension turns each into repositories of
/// dependencies (a hub), so a change to one rewrites those repositories and
/// the rules of the packages that use them, none of which is in the diff.
const LOCKFILES: &[&str] = &[
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "go.mod",
    "go.sum",
    "go.work",
    "go.work.sum",
    "Cargo.toml",
    "Cargo.lock",
];

/// Whether a file is a lockfile: one of LOCKFILES, or a rules_jvm_external
/// lock (`maven_install.json`, `<name>_install.json`). A lock named some
/// other way is still one MODULE.bazel reads, so it plans everything.
fn is_lock_name(name: &str) -> bool {
    LOCKFILES.contains(&name) || name.ends_with("_install.json")
}

/// Whether git::build_files_at leaves a file MODULE.bazel names unread: a
/// lockfile, which can be megabytes, and which only says which versions to
/// fetch, not who uses them.
pub(crate) fn is_lockfile(p: &str) -> bool {
    is_lock_name(base_name(p)) || base_name(p) == "MODULE.bazel.lock"
}

fn base_name(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

fn is_build_file(p: &str) -> bool {
    matches!(base_name(p), "BUILD" | "BUILD.bazel")
}

/// How to plan against an older map, given what changed between its commit
/// and the diff base (`between`), and the build files at the diff base and at
/// the head (`trees`, from git::build_files_at), which say who loads a .bzl
/// file and who uses a lockfile's dependencies. Both trees are read because a
/// package that loads a changed macro, or uses a changed hub, at either end
/// can have had its rules rewritten by it.
pub fn widening_for(between: &[String], trees: &[Vec<(String, String)>]) -> Widening {
    widening_for_go(between, trees, None).0
}

/// What the dependency map says Go dependencies reach, and the change's own
/// files, for leaving Go lockfile users out of a widening (see
/// go_users_unneeded).
pub struct GoReach<'a> {
    /// RdepsMap::go_deps_reach: main-repo targets, `//a/b:c`.
    pub reach: &'a [String],
    /// The change's own files.
    pub own: &'a [String],
}

fn is_go_lock(path: &str) -> bool {
    matches!(
        base_name(path),
        "go.mod" | "go.sum" | "go.work" | "go.work.sum"
    )
}

/// widening_for, and whether it left out the BUILD files that use a changed
/// Go lockfile's repositories because no new path through them can reach
/// what is planned (see go_users_unneeded). `go` is None when the map does
/// not say what Go dependencies reach.
pub fn widening_for_go(
    between: &[String],
    trees: &[Vec<(String, String)>],
    go: Option<GoReach>,
) -> (Widening, bool) {
    let (w, skipped, _) = widening_for_scoped(between, trees, go);
    (w, skipped)
}

/// widening_for_go, and the BUILD files in a BuildFiles widening that are
/// there only because they changed in between, and so may be left out when
/// no target of theirs reaches the change (see scope_widening). The rest of
/// a widening stays in, whatever the query says: the .bzl files and lockfiles
/// that changed, the BUILD files that load or use one (bazel query follows
/// no load edge, nor a hub's), and a BUILD file that is not at the head
/// (its package cannot be queried there). Sorted.
pub fn widening_for_scoped(
    between: &[String],
    trees: &[Vec<(String, String)>],
    go: Option<GoReach>,
) -> (Widening, bool, Vec<String>) {
    let mut skipped = false;
    let mut prunable = Vec::new();
    let w = widening(between, trees, go, &mut skipped, &mut prunable);
    (w, skipped, prunable)
}

fn widening(
    between: &[String],
    trees: &[Vec<(String, String)>],
    go: Option<GoReach>,
    skipped: &mut bool,
    prunable: &mut Vec<String>,
) -> Widening {
    let mut build: BTreeSet<String> = BTreeSet::new();
    // The BUILD files that changed in between, and those a changed .bzl or
    // lockfile brings in (whether or not they changed too).
    let mut direct: BTreeSet<String> = BTreeSet::new();
    let mut others: BTreeSet<String> = BTreeSet::new();
    let mut go_users: BTreeSet<String> = BTreeSet::new();
    let mut bzl: Vec<String> = Vec::new();
    let mut locks: Vec<String> = Vec::new();
    let mut graph_wide: Option<String> = None;
    for f in between {
        let name = base_name(f);
        if GRAPH_WIDE_FILES.contains(&name) {
            graph_wide.get_or_insert_with(|| format!("{f} changed since then"));
            continue;
        }
        if is_lock_name(name) {
            locks.push(f.clone());
        } else if name.ends_with(".bzl") {
            bzl.push(f.clone());
        } else if is_build_file(f) {
            build.insert(f.clone());
            direct.insert(f.clone());
        }
    }
    if let Some(f) = bzl.first().filter(|_| trees.is_empty()) {
        return Widening::Full(format!(
            "{f} changed since then and who loads it was not read"
        ));
    }
    if let Some(f) = locks.first().filter(|_| trees.is_empty()) {
        return Widening::Full(format!(
            "{f} changed since then and who uses it was not read"
        ));
    }
    let graphs: Vec<LoadGraph> = trees.iter().map(|t| LoadGraph::new(t)).collect();
    // A root config file (the root BUILD, a non-inert tools/ package) that
    // loads a changed .bzl had its rules rewritten: a root config change, so
    // the older map is not used. This comes before every Full, which plans
    // only the files that changed and so never the rewritten one. (Lockfile
    // users that did not change are exempt from the global gate; a loader of
    // a changed macro is not.)
    // Each .bzl on its own, so the message names the one, and every loader,
    // even of a .bzl MODULE.bazel reads (loaders() refuses those).
    // Whether a loader is a root config file is judged on the tree's content
    // (a graph-scoped tools/ BUILD file is one only when it declares a
    // toolchain or platform), as the plan itself judges it on the checkout.
    for (g, tree) in graphs.iter().zip(trees) {
        let read = |p: &str| tree.iter().find(|(q, _)| q == p).map(|(_, c)| c.clone());
        for b in &bzl {
            let users = g.all_loaders(std::slice::from_ref(b));
            if let Some(f) = users
                .iter()
                .find(|f| check_global_impact_with(&[f.to_string()], &read).0)
            {
                return Widening::RootRewritten(format!("{f} loads {b}, which changed since then"));
            }
        }
    }
    if let Some(why) = graph_wide {
        return Widening::Full(why);
    }
    for (tree, g) in trees.iter().zip(&graphs) {
        if let Some(why) = module_unreadable(&g.module, &g.module_name) {
            return Widening::Full(why);
        }
        if let Some(f) = between
            .iter()
            .find(|f| !locks.contains(f) && g.module_reads.contains(f.as_str()))
        {
            return Widening::Full(format!("{f}, which MODULE.bazel reads, changed since then"));
        }
        match g.loaders(&bzl) {
            Ok(b) => {
                others.extend(b.iter().cloned());
                build.extend(b)
            }
            Err(via) => {
                return Widening::Full(format!(
                    "{} changed since then and {via}, which MODULE.bazel reads, loads it",
                    bzl.join(", ")
                ))
            }
        }
        for lock in &locks {
            match g.lock_users(tree, lock) {
                Ok(b) => {
                    // An unchanged lockfile user skips the global gate, since
                    // its package is planned through the map. Before, a root
                    // config one (root BUILD, non-inert tools/) swept
                    // everything; one that declares a toolchain keeps that
                    // protection, as toolchain resolution is in no map. A
                    // toolchain elsewhere was never covered, on any plan, a
                    // fresh map's included: that gap is not this rule's.
                    if let Some(f) = b.iter().find(|f| {
                        check_global_impact(&[f.to_string()]).0 && declares_toolchain(g, tree, f)
                    }) {
                        return Widening::RootRewritten(format!(
                            "{f} declares a toolchain and uses {lock}, which changed since then"
                        ));
                    }
                    if is_go_lock(lock) {
                        go_users.extend(b)
                    } else {
                        others.extend(b.iter().cloned());
                        build.extend(b)
                    }
                }
                Err(why) => return Widening::Full(format!("{lock} changed since then and {why}")),
            }
        }
    }
    // The .bzl files and lockfiles themselves too: a target can use one as a
    // file (a bzl_library, a docs test's data, a license check) without
    // loading it, and its package is planned as it would be were the change
    // this entry's own.
    build.extend(bzl);
    build.extend(locks.iter().cloned());
    *skipped = !go_users.is_empty()
        && locks.iter().all(|l| is_go_lock(l))
        && go.is_some_and(|go| go_users_unneeded(&go, &graphs, trees, &build));
    if !*skipped {
        others.extend(go_users.iter().cloned());
        build.extend(go_users);
    }
    // The BUILD files in only because they changed in between (not because
    // they load a changed .bzl or use a changed hub, which bazel query
    // cannot follow), and still at the head, where scope_widening asks
    // about them.
    let head = trees.last();
    prunable.extend(
        direct
            .iter()
            .filter(|f| {
                !others.contains(*f) && head.is_some_and(|t| t.iter().any(|(p, _)| p == *f))
            })
            .cloned(),
    );
    if build.is_empty() {
        Widening::None
    } else {
        Widening::BuildFiles(build.into_iter().collect())
    }
}

/// Whether `file` declares a toolchain: its content, or that of a
/// main-repository .bzl it loads (directly or through other .bzl files), has
/// a call whose name ends in `toolchain(` (`toolchain(`, `go_toolchain(`,
/// ...), so a toolchain a macro declares counts too. Matched as text, so a
/// mention in a comment counts as well: a wrong match refuses the map, which
/// runs more, never less. A macro from another repository is not read.
fn declares_toolchain(g: &LoadGraph, tree: &[(String, String)], file: &str) -> bool {
    let mut reach: BTreeSet<&str> = BTreeSet::from([file]);
    loop {
        let before = reach.len();
        for (loaded, by) in &g.loaded_by {
            if by.iter().any(|b| reach.contains(b.as_str())) {
                reach.insert(loaded.as_str());
            }
        }
        if reach.len() == before {
            break;
        }
    }
    tree.iter()
        .any(|(p, c)| reach.contains(p.as_str()) && c.contains("toolchain("))
}

/// Whether a go.mod or go.work replaces a module with a directory (`=> ./x`,
/// `=> ../x`, `=> /x`): go_deps then makes a repository of files in this
/// one, which a Go lockfile change can add without any patch or MODULE.bazel
/// change. Go users are then planned the broad way.
pub fn has_local_replace(go_file: &str) -> bool {
    go_file.lines().any(|line| {
        let line = line.split("//").next().unwrap_or("");
        line.split_once("=>").is_some_and(|(_, to)| {
            // Go accepts a path quoted, `"../x"` or `` `../x` ``.
            let to = to.trim_start().trim_start_matches(['"', '`']);
            let to = to.trim_end().trim_end_matches(['"', '`']);
            to.starts_with("./")
                || to.starts_with("../")
                || to.starts_with('/')
                || to == "."
                || to == ".."
        })
    })
}

/// Whether the BUILD files that use a changed Go lockfile's repositories can
/// be left out of a widening. The lockfile rewrites only the repositories
/// go_deps makes, so a path it newly opens from a test into this repository
/// leaves them by an edge the map's graph already has: a new edge out of them
/// would need a changed patch or MODULE.bazel, which keep the map out anyway,
/// and a Go module cannot import one of this repository's own modules, since
/// go_deps maps no repository to them. So everything such a path reaches is
/// in what the map says Go dependencies reach. When nothing planned (the
/// change's own files and `planned`, the rest of the widening) is in a
/// package of that, no test newly reaches it through Go, and the users need
/// not be planned. Also required: every main-repo label a go_deps tag in
/// MODULE.bazel names, directly or in a patch it applies, is in that reach,
/// so a patched module no test reached when the map was built cannot bring
/// in an edge the map never saw. Checked at the base and at the head.
fn go_users_unneeded(
    go: &GoReach,
    graphs: &[LoadGraph],
    trees: &[Vec<(String, String)>],
    planned: &BTreeSet<String>,
) -> bool {
    let reach: BTreeSet<&str> = go.reach.iter().map(|s| s.as_str()).collect();
    let reach_packages: BTreeSet<&str> = go
        .reach
        .iter()
        .filter_map(|l| l.strip_prefix("//").and_then(|r| r.split_once(':')))
        .map(|(pkg, _)| pkg)
        .collect();
    for (g, tree) in graphs.iter().zip(trees) {
        let Some(named) = go_deps_main_labels(g, tree) else {
            return false;
        };
        if named.iter().any(|l| !reach.contains(l.as_str())) {
            return false;
        }
        if go
            .own
            .iter()
            .chain(planned)
            .any(|f| reach_packages.contains(package_of(f, &g.packages)))
        {
            return false;
        }
    }
    true
}

/// Every main-repo label (`//a/b:c`) the go_deps tags in MODULE.bazel name
/// as `@@//`, `@//` or `@<module name>//`, in their arguments or in a patch
/// they apply. None when a patch cannot be read.
fn go_deps_main_labels(g: &LoadGraph, tree: &[(String, String)]) -> Option<BTreeSet<String>> {
    let calls = module_calls(&g.module);
    let vars: BTreeSet<&str> = calls
        .iter()
        .filter(|c| c.callee == "use_extension")
        .filter(|c| {
            c.args
                .get(1)
                .and_then(|(k, v)| if k.is_none() { string_value(v) } else { None })
                .is_some_and(|e| e == "go_deps")
        })
        .filter_map(|c| c.target.as_deref())
        .collect();
    let mut out = BTreeSet::new();
    for c in &calls {
        let Some((var, _)) = c.callee.split_once('.') else {
            continue;
        };
        if !vars.contains(var) {
            continue;
        }
        for (_, raw) in &c.args {
            out.extend(main_repo_refs(raw, &g.module_name));
            for lit in string_literals(raw) {
                if lit.ends_with(".patch") || lit.ends_with(".diff") {
                    let path = resolve_label(&lit, "MODULE.bazel", &g.packages, &g.module_name)?;
                    let (_, content) = tree.iter().find(|(p, _)| *p == path)?;
                    out.extend(main_repo_refs(content, &g.module_name));
                }
            }
        }
    }
    Some(out)
}

/// The main-repo labels written in `text` as `@@//x:y`, `@//x:y` or
/// `@<module name>//x:y`, as `//x:y` (`//x` is `//x:x`).
pub(crate) fn main_repo_refs(text: &str, module_name: &str) -> Vec<String> {
    let mut starts: Vec<usize> = text.match_indices("@//").map(|(i, _)| i + 1).collect();
    if !module_name.is_empty() {
        let named = format!("@{module_name}//");
        starts.extend(text.match_indices(&named).map(|(i, _)| i + named.len() - 2));
    }
    starts
        .into_iter()
        .filter_map(|s| {
            let after = &text[s..];
            let end = after
                .find(|c: char| {
                    matches!(c, '"' | '\'' | ')' | ']' | ',' | '}' | '(' | '[') || c.is_whitespace()
                })
                .unwrap_or(after.len());
            let abs = after[..end].strip_prefix("//")?;
            Some(match abs.split_once(':') {
                Some((p, n)) => format!("//{p}:{n}"),
                None => format!("//{abs}:{}", base_name(abs)),
            })
        })
        .collect()
}

/// The log's account of a widening, after "note: dependency map is from N
/// commit(s) back (...)".
pub fn widening_note(w: &Widening) -> String {
    match w {
        Widening::None => "nothing since then changed the build graph, so it plans this change's own files as a map of the diff base would".to_string(),
        Widening::BuildFiles(b) => {
            let shown: Vec<&str> = b.iter().take(5).map(|s| s.as_str()).collect();
            let more = if b.len() > 5 {
                format!(" and {} more", b.len() - 5)
            } else {
                String::new()
            };
            format!(
                "since then the build graph changed only in the packages of {}{more} (their BUILD or .bzl files, macros they load, or dependencies they use from a lockfile), so it plans this change's own files plus those",
                shown.join(", ")
            )
        }
        Widening::Full(why) => {
            format!("{why}, so everything changed since that commit counts as changed")
        }
        Widening::RootRewritten(why) => {
            format!("{why}: a root config change, so the map is not used")
        }
    }
}

/// Who loads what, at one commit: built from its BUILD, .bzl and
/// MODULE.bazel files.
struct LoadGraph {
    /// Each loaded file, by path, and the files that load it.
    loaded_by: BTreeMap<String, Vec<String>>,
    /// Main-repository files MODULE.bazel names: extensions, lockfiles,
    /// patches. What they produce is not in any BUILD file.
    module_reads: BTreeSet<String>,
    /// MODULE.bazel itself, and what resolving its labels needs.
    module: String,
    packages: BTreeSet<String>,
    module_name: String,
}

/// The main-repository files MODULE.bazel names in a tree (see LoadGraph).
pub(crate) fn module_named_files(tree: &[(String, String)]) -> BTreeSet<String> {
    LoadGraph::new(tree).module_reads
}

impl LoadGraph {
    fn new(tree: &[(String, String)]) -> LoadGraph {
        let packages: BTreeSet<String> = tree
            .iter()
            .filter(|(p, _)| is_build_file(p))
            .map(|(p, _)| parent_dir(p).to_string())
            .collect();
        let module = tree
            .iter()
            .find(|(p, _)| p == "MODULE.bazel")
            .map(|(_, c)| c.as_str())
            .unwrap_or("");
        let module_name = module_name(module);
        let mut module_reads = BTreeSet::new();
        for lit in string_literals(module) {
            if lit.starts_with("//") || lit.starts_with('@') {
                if let Some(p) = resolve_label(&lit, "MODULE.bazel", &packages, &module_name) {
                    module_reads.insert(p);
                }
            }
        }
        let mut loaded_by: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (path, content) in tree {
            if path == "MODULE.bazel" {
                continue;
            }
            for label in load_labels(content) {
                if let Some(target) = resolve_label(&label, path, &packages, &module_name) {
                    loaded_by.entry(target).or_default().push(path.clone());
                }
            }
        }
        LoadGraph {
            loaded_by,
            module_reads,
            module: module.to_string(),
            packages,
            module_name,
        }
    }

    /// The BUILD files that use the hub a changed lockfile feeds: those that
    /// name one of its repositories in a string (a load of its macros, a
    /// dependency label), directly or through a .bzl file they load.
    ///
    /// That is enough because only these packages can gain an edge from the
    /// change: a hub's own repositories may gain edges among themselves, but
    /// a path from a test to a main-repository package that runs through one
    /// enters the hub from a package that names it, and that package reached
    /// the test before the change too. Err is the reason the users cannot be
    /// listed: no extension MODULE.bazel names is known to read the file, or
    /// a file MODULE.bazel reads names the hub, so another repository may
    /// depend on it from outside any BUILD file.
    fn lock_users(
        &self,
        tree: &[(String, String)],
        lock: &str,
    ) -> Result<BTreeSet<String>, String> {
        let (apparent, hubs) =
            lock_repos(lock, &self.module, &self.packages, &self.module_name, tree)?;
        let mut build = BTreeSet::new();
        let mut bzl = Vec::new();
        for (path, content) in tree {
            // A Cargo manifest is read for its path dependencies, not as a
            // build file.
            if base_name(path) == "Cargo.toml" {
                continue;
            }
            let Some(repo) = string_literals(content)
                .iter()
                .find_map(|l| named_repo(l, &apparent, &hubs))
            else {
                continue;
            };
            if path == "MODULE.bazel" {
                return Err(format!(
                    "MODULE.bazel names @{repo}, which it feeds, so another repository may depend on it"
                ));
            }
            if self.module_reads.contains(path) {
                return Err(format!(
                    "{path}, which MODULE.bazel reads, names @{repo}, which it feeds"
                ));
            }
            if is_build_file(path) {
                build.insert(path.clone());
            } else {
                bzl.push(path.clone());
            }
        }
        let loaders = self.loaders(&bzl).map_err(|via| {
            format!(
                "{via}, which MODULE.bazel reads, loads a file that names a repository it feeds"
            )
        })?;
        build.extend(loaders);
        Ok(build)
    }

    /// The BUILD files that load any of `bzl`, directly or through other .bzl
    /// files; Err names a file MODULE.bazel reads that loads one of them.
    fn loaders(&self, bzl: &[String]) -> Result<BTreeSet<String>, String> {
        self.loaders_where(bzl, true)
    }

    /// Every BUILD file that loads one of `bzl`, directly or through other
    /// .bzl files, even where MODULE.bazel reads one of them: for asking
    /// whether a root config file loads it, which is so either way.
    fn all_loaders(&self, bzl: &[String]) -> BTreeSet<String> {
        self.loaders_where(bzl, false).unwrap_or_default()
    }

    fn loaders_where(
        &self,
        bzl: &[String],
        refuse_module_reads: bool,
    ) -> Result<BTreeSet<String>, String> {
        let mut out = BTreeSet::new();
        let mut seen: BTreeSet<String> = bzl.iter().cloned().collect();
        let mut todo: Vec<String> = bzl.to_vec();
        while let Some(f) = todo.pop() {
            if refuse_module_reads && self.module_reads.contains(&f) {
                return Err(f);
            }
            for by in self.loaded_by.get(&f).into_iter().flatten() {
                if is_build_file(by) {
                    out.insert(by.clone());
                } else if seen.insert(by.clone()) {
                    todo.push(by.clone());
                }
            }
        }
        Ok(out)
    }
}

/// The repositories a lockfile feeds, as files may name them: by the names
/// `use_repo` gives them, and by their own (canonical labels end in it).
/// Go's go_deps reads go.work and every module's go.mod and go.sum it lists,
/// so a Go file feeds every repository go_deps makes; a Cargo.toml feeds the
/// crate hub of the nearest workspace at or above it, and a Cargo.lock the
/// hub that names it; a pnpm file feeds the npm_translate_lock hub of its
/// lock; a Maven lock feeds the rules_jvm_external hub whose `lock_file` it
/// is. Err says why they cannot be told.
fn lock_repos(
    lock: &str,
    module: &str,
    packages: &BTreeSet<String>,
    module_name: &str,
    tree: &[(String, String)],
) -> Result<(BTreeSet<String>, BTreeSet<String>), String> {
    // What cannot be read is never taken to name nothing: it plans
    // everything instead.
    let unreadable = |what: &str| {
        Err(format!(
            "{what} in MODULE.bazel is not one string, so who uses it cannot be told"
        ))
    };
    let calls = module_calls(module);
    let mut ext: BTreeMap<&str, String> = BTreeMap::new();
    for c in calls.iter().filter(|c| c.callee == "use_extension") {
        let Some(var) = c.target.as_deref() else {
            continue;
        };
        let first_two: Vec<Option<String>> = c
            .args
            .iter()
            .take(2)
            .map(|(k, v)| if k.is_none() { string_value(v) } else { None })
            .collect();
        match first_two.as_slice() {
            [Some(_), Some(e)] => {
                ext.insert(var, e.clone());
            }
            _ => return unreadable(&format!("the use_extension for {var}")),
        }
    }
    // Each extension variable's repositories: (name files use, repository).
    let mut visible: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for c in calls.iter().filter(|c| c.callee == "use_repo") {
        let mut args = c.args.iter();
        let Some((None, var)) = args.next() else {
            return unreadable("a use_repo");
        };
        let var = var.trim().to_string();
        for (key, raw) in args {
            let Some(repo) = string_value(raw) else {
                return unreadable(&format!("the use_repo of {var}"));
            };
            visible
                .entry(var.clone())
                .or_default()
                .push((key.clone().unwrap_or_else(|| repo.clone()), repo));
        }
    }
    // The tags that read a lockfile must name it in plain strings.
    for c in &calls {
        let Some((var, tag)) = c.callee.split_once('.') else {
            continue;
        };
        let keys: &[&str] = match tag {
            "from_cargo" => &["name", "cargo_lock", "cargo_toml"],
            "npm_translate_lock" => &["name", "pnpm_lock"],
            "install" if ext.get(var).is_some_and(|e| e == "maven") => &["name", "lock_file"],
            _ => &[],
        };
        let bad = keys.iter().find(|k| {
            c.args
                .iter()
                .any(|(kk, v)| kk.as_deref() == Some(**k) && string_value(v).is_none())
        });
        if let Some(k) = bad {
            return unreadable(&format!("the {k} of a {}", c.callee));
        }
    }
    let name = base_name(lock);
    let dir = parent_dir(lock);
    let label_path = |l: &str| resolve_label(l, "MODULE.bazel", packages, module_name);
    // A crate hub's workspace: where its manifest, or else its lock, is.
    let cargo_root = |c: &ModuleCall| {
        c.kw("cargo_toml")
            .or_else(|| c.kw("cargo_lock"))
            .and_then(|l| label_path(&l))
            .map(|p| parent_dir(&p).to_string())
    };
    // (extension variable, its repository; None for all of them)
    let mut fed: Vec<(String, Option<String>)> = Vec::new();
    // Every crate hub, with its workspace, when a manifest changed.
    let mut manifest_of: Vec<(String, String, String)> = Vec::new();
    for c in &calls {
        let Some((var, tag)) = c.callee.split_once('.') else {
            continue;
        };
        let feeds = match (name, tag) {
            // The lock it names, or, naming none, the one beside its manifest.
            ("Cargo.lock", "from_cargo") => match c.kw("cargo_lock") {
                Some(l) => label_path(&l).is_some_and(|p| p == lock),
                None => c
                    .kw("cargo_toml")
                    .and_then(|l| label_path(&l))
                    .is_none_or(|p| parent_dir(&p) == dir),
            },
            // Every crate hub is weighed for a manifest, below.
            ("Cargo.toml", "from_cargo") => {
                let (Some(hub), Some(root)) = (c.kw("name"), cargo_root(c)) else {
                    return Err(format!(
                        "a {} in MODULE.bazel has no name or no Cargo file, so its workspace cannot be placed",
                        c.callee
                    ));
                };
                manifest_of.push((var.to_string(), hub, root));
                false
            }
            ("pnpm-lock.yaml" | "pnpm-workspace.yaml", "npm_translate_lock") => c
                .kw("pnpm_lock")
                .and_then(|l| label_path(&l))
                .is_some_and(|p| {
                    p == lock || (name == "pnpm-workspace.yaml" && parent_dir(&p) == dir)
                }),
            (_, "install") if ext.get(var).is_some_and(|e| e == "maven") => c
                .kw("lock_file")
                .and_then(|l| label_path(&l))
                .is_some_and(|p| p == lock),
            _ => false,
        };
        if feeds {
            // rules_jvm_external names an unnamed install's hub "maven".
            let default = (tag == "install").then(|| "maven".to_string());
            let Some(hub) = c.kw("name").or(default) else {
                return Err(format!(
                    "the {} in MODULE.bazel that reads it has no name",
                    c.callee
                ));
            };
            fed.push((var.to_string(), Some(hub)));
        }
    }
    if name == "Cargo.toml" {
        fed.extend(cargo_manifest_hubs(dir, &manifest_of, tree));
    }
    if matches!(name, "go.mod" | "go.sum" | "go.work" | "go.work.sum") {
        fed.extend(
            ext.iter()
                .filter(|(_, e)| *e == "go_deps")
                .map(|(var, _)| (var.to_string(), None)),
        );
    }
    if fed.is_empty() {
        return Err("no module extension MODULE.bazel names is known to read it".to_string());
    }
    let mut apparent = BTreeSet::new();
    let mut hubs = BTreeSet::new();
    for (var, hub) in fed {
        if let Some(h) = &hub {
            hubs.insert(h.clone());
        }
        for (seen_as, repo) in visible.get(&var).into_iter().flatten() {
            if hub.as_ref().is_none_or(|h| h == repo) {
                apparent.insert(seen_as.clone());
                hubs.insert(repo.clone());
            }
        }
    }
    Ok((apparent, hubs))
}

/// The crate hubs a changed manifest in `dir` feeds, given every crate hub
/// as (extension variable, hub, workspace directory). Cargo takes the
/// nearest workspace above a manifest (a member naming another with
/// `package.workspace` aside), and a hub also reads every manifest its
/// workspace reaches by path: `foo = { path = "../../packages/foo" }`,
/// followed on from there. Any string in a manifest that names a directory
/// holding another manifest counts as such a path.
fn cargo_manifest_hubs(
    dir: &str,
    hubs: &[(String, String, String)],
    tree: &[(String, String)],
) -> Vec<(String, Option<String>)> {
    let under =
        |d: &str, root: &str| root.is_empty() || d == root || d.starts_with(&format!("{root}/"));
    let manifests: BTreeMap<&str, &str> = tree
        .iter()
        .filter(|(p, _)| base_name(p) == "Cargo.toml")
        .map(|(p, c)| (parent_dir(p), c.as_str()))
        .collect();
    // The workspaces nearest to a directory (more than one only when hubs
    // share a workspace).
    let owners = |d: &str| -> Vec<&(String, String, String)> {
        let near = hubs
            .iter()
            .filter(|(_, _, r)| under(d, r))
            .map(|(_, _, r)| r.len())
            .max();
        hubs.iter()
            .filter(|(_, _, r)| under(d, r) && Some(r.len()) == near)
            .collect()
    };
    let mut out: BTreeSet<(String, String)> = owners(dir)
        .into_iter()
        .map(|(v, h, _)| (v.clone(), h.clone()))
        .collect();
    for (var, hub, root) in hubs {
        // The manifests this hub's workspace holds, then what they reach.
        let mut todo: Vec<String> = manifests
            .keys()
            .filter(|d| owners(d).iter().any(|(_, h, r)| h == hub && r == root))
            .map(|d| d.to_string())
            .collect();
        let mut seen: BTreeSet<String> = todo.iter().cloned().collect();
        while let Some(d) = todo.pop() {
            for lit in string_literals(manifests.get(d.as_str()).copied().unwrap_or("")) {
                let Some(to) = join_relative(&d, &lit) else {
                    continue;
                };
                if manifests.contains_key(to.as_str()) && seen.insert(to.clone()) {
                    todo.push(to);
                }
            }
        }
        if seen.contains(dir) {
            out.insert((var.clone(), hub.clone()));
        }
    }
    out.into_iter().map(|(v, h)| (v, Some(h))).collect()
}

/// `rel` taken from directory `dir`, as a repository path, or None when it
/// is not a relative path inside the repository.
fn join_relative(dir: &str, rel: &str) -> Option<String> {
    // Any other string is joined too: one that is no path names no
    // directory holding a manifest, and taking a path in that does is only
    // ever more to plan.
    if rel.is_empty() || rel.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in rel.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

/// The repository a string names (`@name//...`, `@@name//...`, or a
/// canonical name ending in `+name`), if it is one of these.
fn named_repo(lit: &str, apparent: &BTreeSet<String>, hubs: &BTreeSet<String>) -> Option<String> {
    let b = lit.as_bytes();
    let repo_char =
        |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-' | b'+' | b'~');
    let mut i = 0;
    while let Some(j) = lit[i..].find('@') {
        let at = i + j;
        let start = if b.get(at + 1) == Some(&b'@') {
            at + 2
        } else {
            at + 1
        };
        let mut end = start;
        while end < b.len() && repo_char(b[end]) {
            end += 1;
        }
        let repo = &lit[start..end];
        let canonical_of = |h: &String| {
            repo.strip_suffix(h.as_str())
                .is_some_and(|p| p.ends_with('+') || p.ends_with('~'))
        };
        if !repo.is_empty()
            && (apparent.contains(repo) || hubs.contains(repo) || hubs.iter().any(canonical_of))
        {
            return Some(repo.to_string());
        }
        i = end.max(at + 1);
    }
    None
}

/// A top-level call in MODULE.bazel: `target = callee(args)`, or
/// `callee(args)`.
struct ModuleCall {
    target: Option<String>,
    callee: String,
    /// (keyword, value as written), in order; None for a positional one.
    args: Vec<(Option<String>, String)>,
}

impl ModuleCall {
    /// A keyword argument's value, when it is one string.
    fn kw(&self, key: &str) -> Option<String> {
        self.args
            .iter()
            .find(|(k, _)| k.as_deref() == Some(key))
            .and_then(|(_, v)| string_value(v))
    }
}

/// An argument's value when it is a single string literal.
fn string_value(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if !raw.starts_with(['"', '\'']) || raw.len() < 2 {
        return None;
    }
    if !raw[string_end(raw.as_bytes(), 0)..].trim().is_empty() {
        return None;
    }
    string_literals(raw).into_iter().next()
}

/// Why the files MODULE.bazel reads cannot all be told, if they cannot.
/// They are the main-repository labels its strings spell out
/// (LoadGraph::new), wherever the string sits: a tag, a list, a constant a
/// tag uses. What that misses is a file named in another file it
/// `include()`s, or a label it builds from pieces: a statement that builds
/// strings (`+`, `%`, `.format`, `.join`) beside a main-repository label, or
/// from a name that holds one. Building strings with no label in sight (a
/// URL from a version) is fine.
fn module_unreadable(module: &str, module_name: &str) -> Option<String> {
    if let Some(c) = module_calls(module).iter().find(|c| c.callee == "include") {
        return Some(format!(
            "MODULE.bazel includes {}, whose extension tags are not read",
            c.args.first().map(|(_, v)| v.trim()).unwrap_or("a file")
        ));
    }
    let main_label = |l: &str| {
        l.find("//").is_some_and(|k| {
            let repo = &l[..k];
            repo.is_empty() || {
                let name = repo.trim_start_matches('@');
                repo.starts_with('@') && (name.is_empty() || name == module_name)
            }
        })
    };
    let statements = module_statements(module);
    let words = |code: &str| -> Vec<String> {
        code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    // A function can build strings from the labels it is called with, out
    // of sight of the call.
    if let Some((text, _)) = statements.iter().find(|(_, code)| {
        code.trim_start().starts_with("def ") || words(code).iter().any(|w| w == "lambda")
    }) {
        return Some(format!(
            "MODULE.bazel defines a function ({}), whose callers' strings cannot be followed",
            text.trim().lines().next().unwrap_or("")
        ));
    }
    // Names bound to something that spells out a label, or to another such
    // name, followed to the end.
    let bindings: Vec<(&str, &str, &str)> = statements
        .iter()
        .filter_map(|(text, code)| {
            let (name, rest) = code.split_once('=')?;
            let name = name.trim();
            let ok = !rest.starts_with('=')
                && !name.is_empty()
                && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
            ok.then_some((name, text.as_str(), rest))
        })
        .collect();
    let mut holds_label: BTreeSet<String> = BTreeSet::new();
    loop {
        let before = holds_label.len();
        for (name, text, rest) in &bindings {
            if string_literals(text).iter().any(|l| main_label(l))
                || words(rest).iter().any(|w| holds_label.contains(w))
            {
                holds_label.insert(name.to_string());
            }
        }
        if holds_label.len() == before {
            break;
        }
    }
    for (text, code) in &statements {
        let builds =
            code.contains(['+', '%']) || code.contains(".format(") || code.contains(".join(");
        if !builds {
            continue;
        }
        if let Some(l) = string_literals(text).into_iter().find(|l| main_label(l)) {
            return Some(format!(
                "MODULE.bazel builds strings in a statement that spells out \"{l}\", so the files it reads cannot be told"
            ));
        }
        if let Some(n) = words(code).into_iter().find(|w| holds_label.contains(w)) {
            return Some(format!(
                "MODULE.bazel builds strings from {n}, which spells out a label, so the files it reads cannot be told"
            ));
        }
    }
    None
}

/// MODULE.bazel's top-level statements, each as its text and its code: the
/// text with every string emptied and comments left out.
fn module_statements(src: &str) -> Vec<(String, String)> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let (mut text, mut code) = (String::new(), String::new());
    let mut depth = 0usize;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'#' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'"' || c == b'\'' {
            let end = string_end(b, i);
            text.push_str(&src[i..end]);
            code.push_str("\"\"");
            i = end;
            continue;
        }
        match c {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'\n' if depth == 0 => {
                if !code.trim().is_empty() {
                    out.push((std::mem::take(&mut text), std::mem::take(&mut code)));
                }
                text.clear();
                code.clear();
                i += 1;
                continue;
            }
            _ => {}
        }
        let n = src[i..].chars().next().map_or(1, char::len_utf8);
        text.push_str(&src[i..i + n]);
        code.push_str(&src[i..i + n]);
        i += n;
    }
    if !code.trim().is_empty() {
        out.push((text, code));
    }
    out
}

/// Past the end of the string literal that opens at `i` (or of its line, or
/// of `b`, when it is not closed).
fn string_end(b: &[u8], i: usize) -> usize {
    let c = b[i];
    let triple = i + 2 < b.len() && b[i + 1] == c && b[i + 2] == c;
    let open = if triple { 3 } else { 1 };
    let mut k = i + open;
    while k < b.len() {
        if b[k] == b'\\' {
            k += 2;
            continue;
        }
        if b[k] == c && (!triple || (k + 2 < b.len() && b[k + 1] == c && b[k + 2] == c)) {
            return k + open;
        }
        if !triple && b[k] == b'\n' {
            return k;
        }
        k += 1;
    }
    b.len()
}

/// The calls at the top level of MODULE.bazel, in order.
fn module_calls(src: &str) -> Vec<ModuleCall> {
    let b = src.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'.';
    let mut out = Vec::new();
    let mut target: Option<String> = None;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'#' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'"' || c == b'\'' {
            i = string_end(b, i);
            target = None;
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < b.len() && ident(b[i]) {
                i += 1;
            }
            let name = &src[start..i];
            let mut k = i;
            while k < b.len() && (b[k] == b' ' || b[k] == b'\t') {
                k += 1;
            }
            if b.get(k) == Some(&b'=') && b.get(k + 1) != Some(&b'=') {
                target = Some(name.to_string());
                i = k + 1;
            } else if b.get(k) == Some(&b'(') {
                let (end, args) = call_args(src, k);
                out.push(ModuleCall {
                    target: target.take(),
                    callee: name.to_string(),
                    args,
                });
                i = end;
            } else {
                target = None;
            }
            continue;
        }
        if !c.is_ascii_whitespace() {
            target = None;
        }
        i += 1;
    }
    out
}

/// The arguments of the call whose `(` is at `open`, and where it ends.
fn call_args(src: &str, open: usize) -> (usize, Vec<(Option<String>, String)>) {
    let b = src.as_bytes();
    let mut depth = 0usize;
    let mut i = open + 1;
    let mut start = i;
    let mut pieces: Vec<String> = Vec::new();
    // The argument's text with its comments left out.
    let mut piece = String::new();
    let mut end = b.len();
    while i < b.len() {
        let c = b[i];
        if c == b'#' {
            piece.push_str(&src[start..i]);
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            start = i;
            continue;
        }
        if c == b'"' || c == b'\'' {
            i = string_end(b, i);
            continue;
        }
        match c {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' if depth > 0 => depth -= 1,
            b')' | b']' | b'}' => {
                piece.push_str(&src[start..i]);
                pieces.push(std::mem::take(&mut piece));
                end = i + 1;
                break;
            }
            b',' if depth == 0 => {
                piece.push_str(&src[start..i]);
                pieces.push(std::mem::take(&mut piece));
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if i >= b.len() {
        piece.push_str(&src[start.min(b.len())..]);
        pieces.push(piece);
    }
    let mut args = Vec::new();
    for p in pieces {
        let p = p.trim();
        if p.is_empty() {
            continue;
        }
        let pb = p.as_bytes();
        let mut k = 0;
        while k < pb.len() && (pb[k].is_ascii_alphanumeric() || pb[k] == b'_') {
            k += 1;
        }
        let rest = p[k..].trim_start();
        let is_kw =
            k > 0 && !pb[0].is_ascii_digit() && rest.starts_with('=') && !rest.starts_with("==");
        if is_kw {
            args.push((Some(p[..k].to_string()), rest[1..].trim().to_string()));
        } else {
            args.push((None, p.to_string()));
        }
    }
    (end, args)
}

fn parent_dir(p: &str) -> &str {
    p.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

/// The package a file belongs to: the nearest directory, its own included,
/// that has a BUILD file ("" for the root).
fn package_of<'a>(file: &'a str, packages: &BTreeSet<String>) -> &'a str {
    let mut dir = parent_dir(file);
    loop {
        if packages.contains(dir) || dir.is_empty() {
            return dir;
        }
        dir = parent_dir(dir);
    }
}

/// `module(name = "...")` in MODULE.bazel, or "": the top-level call
/// itself, not one in a comment or a call whose name ends in `module`.
pub(crate) fn module_name(module: &str) -> String {
    module_calls(module)
        .iter()
        .find(|c| c.callee == "module")
        .and_then(|c| c.kw("name"))
        .unwrap_or_default()
}

/// The path of the main-repository file a label names, or None for another
/// repository's. `from` is the file the label is written in.
pub(crate) fn resolve_label(
    label: &str,
    from: &str,
    packages: &BTreeSet<String>,
    module_name: &str,
) -> Option<String> {
    let mut rest = label.trim();
    if let Some(r) = rest.strip_prefix("@@").or_else(|| rest.strip_prefix('@')) {
        let i = r.find("//")?;
        let repo = &r[..i];
        if !repo.is_empty() && repo != module_name {
            return None;
        }
        rest = &r[i..];
    }
    let join = |pkg: &str, name: &str| {
        if pkg.is_empty() {
            name.to_string()
        } else {
            format!("{pkg}/{name}")
        }
    };
    if let Some(abs) = rest.strip_prefix("//") {
        return Some(match abs.split_once(':') {
            Some((pkg, name)) => join(pkg, name),
            None => join(abs, base_name(abs)),
        });
    }
    let name = rest.strip_prefix(':').unwrap_or(rest);
    let pkg = if from == "MODULE.bazel" {
        ""
    } else {
        package_of(from, packages)
    };
    Some(join(pkg, name))
}

/// The first argument of every `load(` call: the file it loads. A `load(`
/// inside a comment or string counts too, which can only add a loader.
pub(crate) fn load_labels(content: &str) -> Vec<String> {
    let b = content.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(j) = content[at..].find("load") {
        let i = at + j;
        at = i + 4;
        let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
        if i > 0 && ident(b[i - 1]) {
            continue;
        }
        let mut k = i + 4;
        while k < b.len() && (b[k] == b' ' || b[k] == b'\t') {
            k += 1;
        }
        if k >= b.len() || b[k] != b'(' {
            continue;
        }
        k += 1;
        // Blank lines and comments may come before the label.
        loop {
            while k < b.len() && b[k].is_ascii_whitespace() {
                k += 1;
            }
            if k < b.len() && b[k] == b'#' {
                while k < b.len() && b[k] != b'\n' {
                    k += 1;
                }
                continue;
            }
            // A line continuation.
            if k + 1 < b.len() && b[k] == b'\\' && (b[k + 1] == b'\n' || b[k + 1] == b'\r') {
                k += 2;
                continue;
            }
            break;
        }
        if let Some(lit) = string_literals(&content[k..]).into_iter().next() {
            if content[k..].starts_with(['"', '\'']) {
                out.push(lit);
            }
        }
    }
    out
}

/// The string literals in Starlark source, in order (one-line and triple
/// quoted, with backslash escapes kept as written: labels have none).
fn string_literals(src: &str) -> Vec<String> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'#' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c != b'"' && c != b'\'' {
            i += 1;
            continue;
        }
        let triple = i + 2 < b.len() && b[i + 1] == c && b[i + 2] == c;
        let open = if triple { 3 } else { 1 };
        let start = i + open;
        let mut k = start;
        loop {
            if k >= b.len() {
                i = k;
                break;
            }
            if b[k] == b'\\' {
                k += 2;
                continue;
            }
            if b[k] == c && (!triple || (k + 2 < b.len() && b[k + 1] == c && b[k + 2] == c)) {
                out.push(src[start..k].to_string());
                i = k + open;
                break;
            }
            if !triple && b[k] == b'\n' {
                i = k;
                break;
            }
            k += 1;
        }
    }
    out
}

/// Whether a map computed at map_commit may stand in for the missing map of
/// base_commit (#2841), what was decided, for the log, and the files changed
/// between them (for widening_for), when it may.
pub fn earlier_map_base(
    g: &dyn RevGraph,
    map_commit: &str,
    base_commit: &str,
    max_behind: i64,
) -> (bool, String, Vec<String>) {
    let short = if map_commit.len() > 12 {
        map_commit.get(..12).unwrap_or(map_commit)
    } else {
        map_commit
    };
    if !g.is_ancestor(map_commit, base_commit) {
        return (
            false,
            format!("dependency map not used (it is for {short}, which is not an ancestor of the diff base)"),
            Vec::new(),
        );
    }
    let behind = match g.commits_between(map_commit, base_commit) {
        Ok(n) => n,
        Err(e) => {
            return (
                false,
                format!("dependency map not used (cannot count commits since {short}: {e})"),
                Vec::new(),
            )
        }
    };
    if behind > max_behind {
        return (
            false,
            format!("dependency map not used (it is {behind} commits behind the diff base, limit {max_behind})"),
            Vec::new(),
        );
    }
    let between = match g.changed_files(map_commit, base_commit) {
        Ok(f) => f,
        Err(e) => {
            return (
                false,
                format!("dependency map not used (cannot list changes since {short}: {e})"),
                Vec::new(),
            )
        }
    };
    let (global, reason) = check_global_impact(&between);
    if global {
        return (
            false,
            format!("dependency map not used (since {short}, {reason})"),
            Vec::new(),
        );
    }
    (
        true,
        format!("note: dependency map is from {behind} commit(s) back ({short})"),
        between,
    )
}
