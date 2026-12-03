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

use crate::{check_global_impact, QueryRunner, RevGraph};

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
    /// macOS unit name to every main-repo package its own targets reach.
    /// `tests` cannot answer this: it holds no manual tests (every Swift
    /// test is manual) and no build-only targets such as app bundles. A unit
    /// that is absent is matched the old, broader way. Optional, so a planner
    /// that predates it ignores it and the schema stays 1.
    pub unit_packages: Option<BTreeMap<String, Vec<String>>>,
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
    let mut out = BTreeMap::new();
    'unit: for (unit, labels) in roots {
        if labels.is_empty() {
            continue;
        }
        let mut pkgs: BTreeSet<String> = BTreeSet::new();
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
            if let Some(deps) = edges.get(n) {
                for d in deps {
                    if seen.insert(d.as_str()) {
                        stack.push(d.as_str());
                    }
                }
            }
        }
        out.insert(unit.clone(), pkgs.into_iter().collect());
    }
    out
}

/// What each macOS unit's targets reach, from two more strict queries.
fn build_unit_packages(
    ctx: &Ctx,
    repo_root: &str,
) -> Result<BTreeMap<String, Vec<String>>, String> {
    let units: Vec<unitfile::Unit> = unitfile::discover(repo_root)?
        .into_iter()
        .filter(|u| is_mac_runner(&u.runner) && !u.test_targets.is_empty())
        .collect();
    if units.is_empty() {
        return Ok(BTreeMap::new());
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
    Ok(compute_unit_packages(&roots, &edges))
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
    // Optional: if it cannot be computed, Mac units are matched the old way.
    // Never let it cost the whole map, which every plan's speed rests on.
    m.unit_packages = match build_unit_packages(ctx, repo_root) {
        Ok(up) if !up.is_empty() => Some(up),
        Ok(_) => None,
        Err(e) => {
            eprintln!("dependency map: no macOS unit packages ({e}); Mac units use the broad rule");
            None
        }
    };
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
        &["schema", "commit", "packages", "tests", "unit_packages"],
        |d, name, x| match name {
            "schema" => d.int(x, &mut m.schema),
            "commit" => d.string(x, &mut m.commit),
            "packages" => d.strings(x, &mut m.packages),
            "unit_packages" => d.strings_map(x, &mut m.unit_packages),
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
    /// Something changed in between whose reach no file list bounds (a
    /// lockfile a module extension reads, a .bzl that MODULE.bazel loads), so
    /// plan everything changed since the map. The string says what, for the log.
    Full(String),
}

/// Files, by name, whose change can rewrite rules in packages other than
/// their own without a BUILD or .bzl file changing: what a module extension
/// generates from them is not in the diff.
const GRAPH_WIDE_FILES: &[&str] = &[
    ".bazelignore",
    "REPO.bazel",
    "WORKSPACE",
    "WORKSPACE.bazel",
    "WORKSPACE.bzlmod",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "go.mod",
    "go.sum",
    "go.work",
    "go.work.sum",
    "Cargo.toml",
    "Cargo.lock",
];

fn base_name(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

fn is_build_file(p: &str) -> bool {
    matches!(base_name(p), "BUILD" | "BUILD.bazel")
}

/// How to plan against an older map, given what changed between its commit
/// and the diff base (`between`), and the build files at the diff base and at
/// the head (`trees`, from git::build_files_at), which say who loads a .bzl
/// file. Both trees are read because a package that loads a changed macro at
/// either end can have had its rules rewritten by it.
pub fn widening_for(between: &[String], trees: &[Vec<(String, String)>]) -> Widening {
    let mut build: BTreeSet<String> = BTreeSet::new();
    let mut bzl: Vec<String> = Vec::new();
    for f in between {
        let name = base_name(f);
        if GRAPH_WIDE_FILES.contains(&name) {
            return Widening::Full(format!("{f} changed since then"));
        }
        if name.ends_with(".bzl") {
            bzl.push(f.clone());
        } else if is_build_file(f) {
            build.insert(f.clone());
        }
    }
    if !bzl.is_empty() && trees.is_empty() {
        return Widening::Full(format!(
            "{} changed since then and who loads it was not read",
            bzl[0]
        ));
    }
    for tree in trees {
        let g = LoadGraph::new(tree);
        if let Some(f) = between.iter().find(|f| g.module_reads.contains(f.as_str())) {
            return Widening::Full(format!("{f}, which MODULE.bazel reads, changed since then"));
        }
        match g.loaders(&bzl) {
            Ok(b) => build.extend(b),
            Err(via) => {
                return Widening::Full(format!(
                    "{} changed since then and {via}, which MODULE.bazel reads, loads it",
                    bzl.join(", ")
                ))
            }
        }
    }
    // The .bzl files themselves too: a target can use one as a file (a
    // bzl_library, a docs test's data) without loading it, and its package
    // is planned as it would be were the change this entry's own.
    build.extend(bzl);
    if build.is_empty() {
        Widening::None
    } else {
        Widening::BuildFiles(build.into_iter().collect())
    }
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
                "since then the build graph changed only in the packages of {}{more} (their BUILD or .bzl files, or macros they load), so it plans this change's own files plus those",
                shown.join(", ")
            )
        }
        Widening::Full(why) => {
            format!("{why}, so everything changed since that commit counts as changed")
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
        }
    }

    /// The BUILD files that load any of `bzl`, directly or through other .bzl
    /// files; Err names a file MODULE.bazel reads that loads one of them.
    fn loaders(&self, bzl: &[String]) -> Result<BTreeSet<String>, String> {
        let mut out = BTreeSet::new();
        let mut seen: BTreeSet<String> = bzl.iter().cloned().collect();
        let mut todo: Vec<String> = bzl.to_vec();
        while let Some(f) = todo.pop() {
            if self.module_reads.contains(&f) {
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

/// `module(name = "...")` in MODULE.bazel, or "".
fn module_name(module: &str) -> String {
    let Some(i) = module.find("module(") else {
        return String::new();
    };
    let rest = &module[i..];
    let end = rest.find(')').unwrap_or(rest.len());
    let call = &rest[..end];
    let cb = call.as_bytes();
    let mut at = 0;
    while let Some(j) = call[at..].find("name") {
        let i = at + j;
        // `name`, not `repo_name` or `name_x`.
        let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
        if (i > 0 && ident(cb[i - 1])) || cb.get(i + 4).is_some_and(|&c| ident(c)) {
            at = i + 4;
            continue;
        }
        let after = call[i + 4..].trim_start();
        if let Some(v) = after.strip_prefix('=') {
            if let Some(lit) = string_literals(v.trim_start()).into_iter().next() {
                return lit;
            }
        }
        at = i + 4;
    }
    String::new()
}

/// The path of the main-repository file a label names, or None for another
/// repository's. `from` is the file the label is written in.
fn resolve_label(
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
fn load_labels(content: &str) -> Vec<String> {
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
